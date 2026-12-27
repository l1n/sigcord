import AVFoundation
import XCTest

@testable import Runner

class RunnerTests: XCTestCase {

  /// AudioChannel.stopRecord's, for a recorder that a call stopped. The file
  /// is made here: nothing opens the microphone.
  func testLengthOfARecording() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).m4a")
    defer { try? FileManager.default.removeItem(at: url) }
    XCTAssertEqual(AudioChannel.length(of: url), 0, "no file")
    try write(seconds: 2, to: url)
    XCTAssertEqual(Double(AudioChannel.length(of: url)), 2000, accuracy: 60)
    try Data("cut off".utf8).write(to: url)
    XCTAssertEqual(AudioChannel.length(of: url), 0, "nothing to play")
  }

  /// App lock that core refuses to open counts as locked, since it may be
  /// on, and core is asked again until it has opened it.
  func testAppLockRefused() {
    var answer: [String: Any]?
    var asked = 0
    let lock = AppLock(core: { _ in
      asked += 1
      return answer
    })
    for n in 1...2 {
      lock.open()
      XCTAssertTrue(lock.locked && lock.on, "refused")
      XCTAssertEqual(asked, n)
    }
    answer = ["on": false, "locked": false]
    lock.open()
    XCTAssertFalse(lock.locked || lock.on, "opened, and off")
    lock.open()
    XCTAssertEqual(asked, 3, "not asked again")
  }

  /// Core gives no answer to something while App lock is on: it may have
  /// been that the app was left, so it's locked, and stays so once core
  /// answers again. With App lock off all stays as it was.
  func testAppLockUnanswered() {
    for on in [true, false] {
      var refuses = false
      var missed: [Bool] = []
      let lock = AppLock(core: { request in
        if refuses { return nil }
        let start = request["method"] as? String == "app_lock_start"
        if start { missed.append(request["missed"] as? Bool ?? false) }
        // What core still believes, unless it's told that it missed something.
        return ["on": on, "locked": on && missed.contains(true)]
      })
      lock.open()
      XCTAssertEqual([lock.on, lock.locked], [on, false])
      refuses = true
      for _ in 1...2 {
        lock.tell(["do": "out_of_sight"])
        XCTAssertEqual([lock.on, lock.locked], [on, on], "no answer, App lock \(on ? "on" : "off")")
      }
      refuses = false
      lock.tell(["do": "look"])
      XCTAssertEqual([lock.on, lock.locked], [on, on], "answers again")
      XCTAssertEqual(missed, on ? [false, true] : [false])
    }
  }

  /// Silence, in the recorder's format. The file is closed as this returns.
  private func write(seconds: Double, to url: URL) throws {
    let settings: [String: Any] = [AVFormatIDKey: Int(kAudioFormatMPEG4AAC), AVSampleRateKey: 44100, AVNumberOfChannelsKey: 1]
    let file = try AVAudioFile(forWriting: url, settings: settings)
    let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(seconds * 44100)))
    buffer.frameLength = buffer.frameCapacity
    try file.write(from: buffer)
  }
}
