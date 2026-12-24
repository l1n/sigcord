import Foundation
import WebRTC

/// The self-tests' made-up sound (Loopback.swift), as Android's
/// MadeUpSound.kt: what stands in for one side's microphone and speaker.
/// WebRTC takes a tone from it, and it listens for the others' tones in what
/// WebRTC would play. The phone's own microphone and speaker aren't opened.
///
/// WebRTC calls this on its worker thread; the sound moves on a thread of
/// its own, 10 ms at a time.
final class MadeUpSound: NSObject, RTCAudioDevice, @unchecked Sendable {
  /// In Hz: whole cycles in 10 ms.
  static let tones = [500, 1100]
  private static let rate = 48_000
  private static let frames = rate / 100

  private let tone: Int
  private let lock = NSLock()
  private var delegate: RTCAudioDeviceDelegate?
  private var playoutReady = false
  private var recordingReady = false
  private var playing = false
  private var recording = false
  /// When it last played, and when it last heard each tone.
  private var playedAt: TimeInterval = 0
  private var heardAt: [Int: TimeInterval] = [:]

  init(tone: Int) { self.tone = tone }

  /// The tones played in the last `seconds`; nil if nothing plays.
  func heard(_ seconds: TimeInterval) -> Set<Int>? {
    locked {
      let since = ProcessInfo.processInfo.systemUptime - seconds
      return playedAt < since ? nil : Set(heardAt.filter { $0.value >= since }.keys)
    }
  }

  private func locked<T>(_ f: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return f()
  }

  private func run() {
    var samples = [Int16](repeating: 0, count: MadeUpSound.frames)
    var next = ProcessInfo.processInfo.systemUptime
    var at: Float64 = 0
    while let (d, play, record) = locked({ delegate.map { ($0, playing, recording) } }) {
      let now = ProcessInfo.processInfo.systemUptime
      samples.withUnsafeMutableBytes { raw in
        var list = AudioBufferList(
          mNumberBuffers: 1, mBuffers: AudioBuffer(mNumberChannels: 1, mDataByteSize: UInt32(raw.count), mData: raw.baseAddress))
        var flags = AudioUnitRenderActionFlags()
        var stamp = AudioTimeStamp()
        stamp.mSampleTime = at
        stamp.mHostTime = mach_absolute_time()
        stamp.mFlags = [.sampleTimeValid, .hostTimeValid]
        let s = raw.bindMemory(to: Int16.self)
        if record {
          // On 300 ms, off 200 ms: noise suppression takes a steady tone away.
          let on = Int(now * 1000) % 500 < 300
          for i in 0..<s.count { s[i] = on ? Int16(8000 * sin(MadeUpSound.angle(tone, i))) : 0 }
          _ = d.deliverRecordedData(&flags, &stamp, 1, UInt32(s.count), &list, nil, nil)
        }
        if play {
          _ = d.getPlayoutData(&flags, &stamp, 0, UInt32(s.count), &list)
          let got = MadeUpSound.tones.filter { MadeUpSound.has(s, $0) }
          locked {
            playedAt = now
            for t in got { heardAt[t] = now }
          }
        }
      }
      at += Float64(MadeUpSound.frames)
      next += 0.01
      Thread.sleep(forTimeInterval: max(0, next - ProcessInfo.processInfo.systemUptime))
    }
  }

  private static func angle(_ tone: Int, _ i: Int) -> Double { 2 * .pi * Double(tone * i) / Double(rate) }

  /// Whether `tone` is most of what these 10 ms carry.
  private static func has(_ s: UnsafeMutableBufferPointer<Int16>, _ tone: Int) -> Bool {
    var (re, im, all) = (0.0, 0.0, 0.0)
    for (i, x) in s.enumerated() {
      let v = Double(x)
      re += v * cos(angle(tone, i))
      im += v * sin(angle(tone, i))
      all += v * v
    }
    let n = Double(s.count)
    // A pure tone's re² + im² is n / 2 times its energy.
    return all / n > 200 * 200 && re * re + im * im > 0.6 * all * n / 2
  }

  // MARK: RTCAudioDevice

  let deviceInputSampleRate = Double(rate)
  let inputIOBufferDuration: TimeInterval = 0.01
  let inputNumberOfChannels = 1
  let inputLatency: TimeInterval = 0
  let deviceOutputSampleRate = Double(rate)
  let outputIOBufferDuration: TimeInterval = 0.01
  let outputNumberOfChannels = 1
  let outputLatency: TimeInterval = 0

  var isInitialized: Bool { locked { delegate != nil } }

  func initialize(with d: RTCAudioDeviceDelegate) -> Bool {
    locked { delegate = d }
    let t = Thread { [self] in run() }
    t.name = "sg-made-up-sound"
    t.start()
    return true
  }

  func terminateDevice() -> Bool {
    locked {
      delegate = nil
      playoutReady = false
      recordingReady = false
      playing = false
      recording = false
    }
    return true
  }

  var isPlayoutInitialized: Bool { locked { playoutReady } }
  func initializePlayout() -> Bool {
    locked { playoutReady = true }
    return true
  }
  var isPlaying: Bool { locked { playing } }
  func startPlayout() -> Bool {
    locked { playing = true }
    return true
  }
  func stopPlayout() -> Bool {
    locked {
      playing = false
      playoutReady = false
    }
    return true
  }

  var isRecordingInitialized: Bool { locked { recordingReady } }
  func initializeRecording() -> Bool {
    locked { recordingReady = true }
    return true
  }
  var isRecording: Bool { locked { recording } }
  func startRecording() -> Bool {
    locked { recording = true }
    return true
  }
  func stopRecording() -> Bool {
    locked {
      recording = false
      recordingReady = false
    }
    return true
  }
}

/// The self-tests' script: steps one after another, each until it shows.
@MainActor
final class LoopbackSteps {
  private struct Step {
    let what: String
    let act: () -> Void
    let until: () -> Bool
  }

  private static let longest: TimeInterval = 20
  private let log: (String) -> Void
  private var steps: [Step] = []

  init(log: @escaping (String) -> Void) { self.log = log }

  func step(_ what: String, _ act: @escaping () -> Void = {}, until: @escaping () -> Bool) {
    steps.append(Step(what: what, act: act, until: until))
  }

  /// What never came, or nil if everything did.
  func run() async -> String? {
    defer { steps = [] }
    for s in steps {
      s.act()
      let end = Date() + LoopbackSteps.longest
      while !s.until() {
        if Date() > end {
          log("never: \(s.what)")
          return s.what
        }
        try? await Task.sleep(nanoseconds: 50_000_000)
      }
      log("ok: \(s.what)")
    }
    return nil
  }
}
