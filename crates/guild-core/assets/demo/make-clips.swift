// Makes the demo's two short clips (see DESIGN.md, Videos and GIFs):
//   owl-flight.mp4  a video: 4 s, 480×270, a moon crossing a night sky
//                   while an owl watches it, a bar along the foot keeping time
//   owl-blink.mp4   a "GIF" (Signal sends GIFs as looping silent MP4s):
//                   2 s, 240×240, an owl that blinks
// H.264 baseline (every phone's decoder plays it), no sound (tests and
// screenshots must never reach a speaker). Run from this folder:
//   swift make-clips.swift
// Checked in, so builds need no encoder; rerun only to change them.

import AVFoundation
import CoreGraphics
import Foundation

func rgb(_ hex: UInt32, _ a: CGFloat = 1) -> CGColor {
  CGColor(red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255, blue: CGFloat(hex & 0xFF) / 255, alpha: a)
}

func circle(_ c: CGContext, _ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ color: CGColor) {
  c.setFillColor(color)
  c.fillEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
}

/// An owl's face at (x, y), `r` across, looking towards `look` (-1…1),
/// its eyes `open` (0 shut … 1 open).
func owl(_ c: CGContext, _ x: CGFloat, _ y: CGFloat, _ r: CGFloat, look: CGFloat, open: CGFloat) {
  // Ears, then the head.
  c.setFillColor(rgb(0x6B4F3A))
  for side: CGFloat in [-1, 1] {
    c.move(to: CGPoint(x: x + side * r * 0.75, y: y + r * 0.55))
    c.addLine(to: CGPoint(x: x + side * r * 0.95, y: y + r * 1.15))
    c.addLine(to: CGPoint(x: x + side * r * 0.35, y: y + r * 0.85))
    c.closePath()
    c.fillPath()
  }
  circle(c, x, y, r, rgb(0x8E6E53))
  circle(c, x, y - r * 0.35, r * 0.55, rgb(0xC9A27E))
  for side: CGFloat in [-1, 1] {
    let ex = x + side * r * 0.42, ey = y + r * 0.18
    circle(c, ex, ey, r * 0.36, rgb(0xF4E7C5))
    if open > 0.05 {
      c.saveGState()
      c.clip(to: CGRect(x: ex - r * 0.4, y: ey - r * 0.4 * open, width: r * 0.8, height: r * 0.8 * open))
      circle(c, ex, ey, r * 0.3, rgb(0xFFB703))
      circle(c, ex + look * r * 0.1, ey, r * 0.15, rgb(0x17181C))
      c.restoreGState()
    } else {
      c.setStrokeColor(rgb(0x3B2A1E))
      c.setLineWidth(max(2, r * 0.06))
      c.move(to: CGPoint(x: ex - r * 0.28, y: ey))
      c.addLine(to: CGPoint(x: ex + r * 0.28, y: ey))
      c.strokePath()
    }
  }
  // The beak.
  c.setFillColor(rgb(0xE8503A))
  c.move(to: CGPoint(x: x - r * 0.12, y: y - r * 0.05))
  c.addLine(to: CGPoint(x: x + r * 0.12, y: y - r * 0.05))
  c.addLine(to: CGPoint(x: x, y: y - r * 0.32))
  c.closePath()
  c.fillPath()
}

func sky(_ c: CGContext, _ w: CGFloat, _ h: CGFloat) {
  let g = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [rgb(0x0B1D51), rgb(0x725CAD)] as CFArray, locations: [0, 1])!
  c.drawLinearGradient(g, start: CGPoint(x: 0, y: h), end: CGPoint(x: 0, y: 0), options: [])
  var seed: UInt32 = 7
  for _ in 0..<40 {
    seed = seed &* 1_103_515_245 &+ 12345
    let sx = CGFloat(seed % 1000) / 1000 * w
    seed = seed &* 1_103_515_245 &+ 12345
    let sy = h * 0.35 + CGFloat(seed % 1000) / 1000 * h * 0.65
    circle(c, sx, sy, 1.2, rgb(0xFFFFFF, 0.8))
  }
}

func flight(_ c: CGContext, _ w: CGFloat, _ h: CGFloat, _ t: CGFloat) {
  sky(c, w, h)
  // The moon crosses from the left (the first frame, the poster) to the right.
  let mx = w * (0.12 + 0.76 * t), my = h * (0.62 + 0.18 * sin(t * .pi))
  circle(c, mx, my, h * 0.11, rgb(0xFFC53D))
  circle(c, mx + h * 0.045, my + h * 0.03, h * 0.09, rgb(0xFFE08A, 0.5))
  // A branch, and the owl on it watching.
  c.setFillColor(rgb(0x3B2A1E))
  c.fill(CGRect(x: w * 0.25, y: h * 0.12, width: w * 0.5, height: h * 0.04))
  owl(c, w * 0.5, h * 0.3, h * 0.15, look: (mx / w - 0.5) * 2, open: 1)
  // Time along the foot, so every frame differs.
  c.setFillColor(rgb(0xFFFFFF, 0.25))
  c.fill(CGRect(x: 0, y: 0, width: w, height: 6))
  c.setFillColor(rgb(0xE8503A))
  c.fill(CGRect(x: 0, y: 0, width: w * t, height: 6))
}

func blink(_ c: CGContext, _ w: CGFloat, _ h: CGFloat, _ i: Int) {
  c.setFillColor(rgb(0x2B3A67))
  c.fill(CGRect(x: 0, y: 0, width: w, height: h))
  // Open, a blink at frames 9–12 of 24, and a little sway.
  let open: [Int: CGFloat] = [9: 0.5, 10: 0, 11: 0, 12: 0.5]
  let sway = sin(CGFloat(i) / 24 * 2 * .pi) * 0.12
  c.saveGState()
  c.translateBy(x: w / 2, y: h * 0.45)
  c.rotate(by: sway)
  owl(c, 0, 0, w * 0.3, look: sway * 4, open: open[i] ?? 1)
  c.restoreGState()
}

func write(_ name: String, w: Int, h: Int, fps: Int32, frames: Int, bitRate: Int, draw: (CGContext, Int) -> Void) throws {
  let url = URL(fileURLWithPath: name)
  try? FileManager.default.removeItem(at: url)
  let out = try AVAssetWriter(outputURL: url, fileType: .mp4)
  out.shouldOptimizeForNetworkUse = true
  let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
    AVVideoCodecKey: AVVideoCodecType.h264,
    AVVideoWidthKey: w,
    AVVideoHeightKey: h,
    AVVideoCompressionPropertiesKey: [
      AVVideoAverageBitRateKey: bitRate,
      AVVideoProfileLevelKey: AVVideoProfileLevelH264BaselineAutoLevel,
      AVVideoMaxKeyFrameIntervalKey: Int(fps) * 2,
    ],
  ])
  input.expectsMediaDataInRealTime = false
  let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
  ])
  out.add(input)
  guard out.startWriting() else { throw out.error ?? NSError(domain: "clips", code: 1) }
  out.startSession(atSourceTime: .zero)
  for i in 0..<frames {
    while !input.isReadyForMoreMediaData { Thread.sleep(forTimeInterval: 0.01) }
    var pb: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &pb)
    guard let buf = pb else { throw NSError(domain: "clips", code: 2) }
    CVPixelBufferLockBaseAddress(buf, [])
    let ctx = CGContext(
      data: CVPixelBufferGetBaseAddress(buf), width: w, height: h, bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buf),
      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)!
    draw(ctx, i)
    CVPixelBufferUnlockBaseAddress(buf, [])
    adaptor.append(buf, withPresentationTime: CMTime(value: CMTimeValue(i), timescale: fps))
  }
  input.markAsFinished()
  let done = DispatchSemaphore(value: 0)
  out.finishWriting { done.signal() }
  done.wait()
  if out.status != .completed { throw out.error ?? NSError(domain: "clips", code: 3) }
  let size = (try FileManager.default.attributesOfItem(atPath: name)[.size] as? Int) ?? 0
  print("\(name): \(size) bytes")
}

try write("owl-flight.mp4", w: 480, h: 270, fps: 24, frames: 96, bitRate: 160_000) { c, i in flight(c, 480, 270, CGFloat(i) / 95) }
try write("owl-blink.mp4", w: 240, h: 240, fps: 12, frames: 24, bitRate: 80_000) { c, i in blink(c, 240, 240, i) }
