import Foundation
import ImageIO
import Metal
import UniformTypeIdentifiers
import simd

typealias V = SIMD3<Float>
struct U {
  var face = V(-0.42, -0.02, 0.90), neck = V(), eyeA = V(0, 0, -9), eyeB = V(0, 0, -9),
    toA = V(0, 0, 1), toB = V(0, 0, 1), foot = V()
  var roll: Float = 0, lean: Float = 0, turn: Float = 0, tall: Float = 1, lift: Float = 0,
    slide: Float = 0, wing: Float = 0, tail: Float = 0
  var lid: Float = 1, arc: Float = 0, note: Float = 0, small: Float = 1, sway: Float = 0
  var cx: Float = 0, cy: Float = 0, wide: Float = 2, ground: Float = -0.77
  var who: Int32 = 0, coat: Int32 = 0, n: Int32 = 392, spp: Int32 = 1, seed: Int32 = 1,
    bare: Int32 = 0
}
/// Everything that moves, in one order.
let names = [
  "fx", "fy", "fz", "nx", "ny", "nz", "roll", "lean", "turn", "tall", "lift", "slide", "wing",
  "tail", "lid", "arc", "note", "sway",
]
//            how fast it follows and how much it swings: the head leads, the body comes after it, what hangs comes last.
let follow: [(Float, Float)] = [
  (17, 0.85), (17, 0.85), (17, 0.85), (13, 0.78), (13, 0.78), (13, 0.78), (15.5, 0.78),
  (10.5, 0.68), (10.5, 0.75), (14, 0.62), (15, 0.7), (10.5, 0.7), (9.5, 0.50), (8.5, 0.48), (26, 1),
  (24, 0.8), (17, 0.72), (6.5, 0.42),
]
typealias Pose = [Float]
func pose(_ d: [String: Float]) -> Pose {
  names.map { d[$0] ?? ($0 == "tall" || $0 == "lid" ? 1 : $0 == "fz" ? 0.9 : 0) }
}
let states = ["rest", "reads", "asks", "found", "sleeps"]
let poses: [[Pose]] = [
  // Pip
  [
    pose(["fx": -0.36, "fy": -0.02]),
    pose([
      "fx": -0.50, "fy": -0.46, "fz": 0.74, "nx": -0.05, "ny": -0.085, "nz": 0.07, "lean": 0.09,
      "turn": 0.04, "tail": 0.26, "wing": 0.05, "tall": 0.985,
    ]),
    pose([
      "fx": -0.24, "fy": 0.12, "fz": 0.96, "roll": 0.44, "nx": -0.055, "ny": 0.015, "nz": 0.05,
      "lean": 0.13, "turn": 0.16, "tail": -0.14, "wing": 0.10, "tall": 1.02,
    ]),
    pose([
      "fx": -0.30, "fy": 0.10, "ny": 0.05, "nx": 0.02, "lean": -0.07, "tall": 1.035, "wing": 0.30,
      "tail": 0.20, "lid": 0, "arc": 1, "note": 1,
    ]),
    pose([
      "fx": -0.32, "fy": -0.36, "fz": 0.84, "nx": 0.03, "ny": -0.125, "nz": 0.03, "tall": 0.93,
      "wing": -0.06, "tail": -0.24, "lid": 0, "arc": -1, "lean": 0.03,
    ]),
  ],
  // Puff
  [
    pose(["fx": -0.25, "fy": -0.05]),
    pose([
      "fx": -0.62, "fy": -0.66, "nx": -0.10, "ny": -0.07, "nz": 0.06, "lean": 0.10, "roll": 0.08,
      "tall": 0.96,
    ]),
    pose([
      "fx": 0.12, "fy": 0.50, "roll": 0.24, "nx": -0.10, "ny": 0.04, "lean": 0.12, "tall": 1.04,
    ]),
    pose([
      "fx": 0.0, "fy": 0.35, "ny": 0.07, "nx": 0.02, "tall": 1.07, "lid": 0, "arc": 1, "note": 1,
      "lean": -0.04,
    ]),
    pose(["fx": 0.0, "fy": -0.45, "ny": -0.11, "tall": 0.87, "lid": 0, "arc": -1]),
  ],
  // Pebble
  [
    pose(["fx": -0.25, "fy": 0.0]),
    pose(["fx": -0.75, "fy": -0.60, "lean": 0.19, "slide": -0.115]),
    pose(["fx": 0.12, "fy": 0.55, "lean": -0.20, "roll": 0.10, "slide": 0.12]),
    pose(["fx": 0.0, "fy": 0.40, "lean": 0.05, "slide": -0.03, "lid": 0, "arc": 1, "note": 1]),
    pose([
      "fx": -0.05, "fy": -0.45, "lean": 0.30, "slide": -0.19, "roll": -0.12, "lid": 0, "arc": -1,
    ]),
  ],
  // Kite
  [
    pose(["fx": -0.3, "fy": 0.0]),
    pose([
      "fx": -0.9, "fy": -0.8, "lean": 0.24, "turn": -0.16, "slide": -0.05, "lift": -0.05,
      "sway": 0.12,
    ]),
    pose([
      "fx": 0.5, "fy": 0.7, "lean": -0.24, "turn": 0.14, "slide": 0.04, "lift": 0.03, "sway": -0.12,
    ]),
    pose([
      "fx": 0.0, "fy": 0.3, "lean": -0.10, "lift": 0.09, "sway": 0.05, "lid": 0, "arc": 1,
      "note": 1,
    ]),
    pose([
      "fx": 0.0, "fy": -0.4, "lean": 0.34, "turn": -0.10, "lift": -0.10, "slide": -0.02,
      "sway": -0.05, "lid": 0, "arc": -1,
    ]),
  ],
]
/// A push at the start of a movement, besides where it goes.
func push(_ who: Int, _ to: Int, _ v: inout Pose) {
  let i = { (n: String) in names.firstIndex(of: n)! }
  if to == 3 {
    v[i("lift")] += who == 3 ? 0.8 : 2.3
    v[i("tall")] += who == 2 ? 0 : 1.1
    v[i("wing")] += 5
    v[i("tail")] += 2
  }
  if to == 2 && who < 2 { v[i("tall")] -= 0.55 }
  if to == 1 && who < 2 { v[i("tall")] -= 0.35 }
}
func uniforms(_ who: Int, _ coat: Int, _ p: Pose, _ n: Int, small: Float = 1, bare: Bool = false)
  -> U
{
  var u = U()
  let g = { (s: String) in p[names.firstIndex(of: s)!] }
  u.who = Int32(who)
  u.coat = Int32(coat)
  u.n = Int32(n)
  u.small = small
  u.bare = bare ? 1 : 0
  u.face = V(g("fx"), g("fy"), g("fz"))
  if who == 0 { u.face = normalize(u.face) }
  u.neck = V(g("nx"), g("ny"), g("nz"))
  u.roll = g("roll")
  u.lean = g("lean")
  u.turn = g("turn")
  u.tall = g("tall")
  u.lift = who == 3 ? g("lift") : max(0, g("lift"))
  u.slide = g("slide")
  u.wing = g("wing")
  u.tail = g("tail")
  u.lid = min(max(g("lid"), 0), 1.1)
  u.arc = g("arc")
  // Under a finger's width the paper is only a spot.
  u.note = who == 1 && small > 1 ? 0 : max(0, g("note"))
  u.sway = g("sway")
  switch who {
  case 1:
    (u.cx, u.cy, u.wide) = small > 1 ? (-0.02, 0.07, 2.0) : (0, 0.02, 2.36)
    u.ground = -0.535
    u.foot = V(0, -0.535, 0)
  case 0:
    (u.cx, u.cy, u.wide) = (0.10, 0.0, 2.36)
    u.ground = -0.775
    u.foot = V(0.06, -0.775, 0)
  case 2:
    (u.cx, u.cy, u.wide) = (0, 0.0, 2.36)
    u.foot = V(0.03, -0.03, 0)
    u.ground = -0.70
    // It rolls on its edge, so its middle goes up as it tips.
    let a = u.lean - 0.10
    let high = (0.66 * 0.66 * cos(a) * cos(a) + 0.86 * 0.86 * sin(a) * sin(a)).squareRoot()
    u.ground = -0.73
    u.lift += high - 0.70
  default: (u.cx, u.cy, u.wide) = (0.10, -0.12, 2.62)
  }
  return u
}
/// Sixty pictures a second of the way from one state to the next.
func way(_ who: Int, _ from: Int, _ to: Int, _ start: (Pose, Pose)? = nil) -> [Pose] {
  var x = start?.0 ?? poses[who][from]
  var v = start?.1 ?? [Float](repeating: 0, count: names.count)
  let end = poses[who][to]
  push(who, to, &v)
  var out = [x]
  var quiet = 0
  for _ in 0..<110 {
    for _ in 0..<8 {
      let h: Float = 1.0 / 480
      for i in 0..<x.count {
        let (w, z) = follow[i]
        v[i] += (w * w * (end[i] - x[i]) - 2 * z * w * v[i]) * h
        x[i] += v[i] * h
        if names[i] == "lift" && who != 3 && x[i] < end[i] && v[i] < 0 {
          x[i] = end[i]
          v[i] = 0
        }
      }
    }
    out.append(x)
    let far = zip(x, end).map { abs($0 - $1) }.max()!
    let speed = v.map { abs($0) }.max()!
    quiet = far < 0.004 && speed < 0.06 ? quiet + 1 : 0
    if quiet > 2 { break }
  }
  return out
}
let dev = MTLCreateSystemDefaultDevice()!
let queue = dev.makeCommandQueue()!
let here = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
let lib = try! dev.makeLibrary(
  source: String(contentsOf: here.appendingPathComponent("creatures.metal"), encoding: .utf8),
  options: nil)
let drawing = try! dev.makeComputePipelineState(function: lib.makeFunction(name: "draw")!)
let settling = try! dev.makeComputePipelineState(function: lib.makeFunction(name: "settle")!)
func render(_ given: U, _ spp: Int, _ path: String) { save(trace(given, spp), Int(given.n), path) }
func trace(_ given: U, _ spp: Int) -> [UInt8] {
  var u = given
  let n = Int(u.n)
  let eyes = dev.makeBuffer(length: 64)!
  let acc = dev.makeBuffer(length: n * n * 16)!
  memset(acc.contents(), 0, n * n * 16)
  func run(_ f: (MTLComputeCommandEncoder) -> Void) {
    let b = queue.makeCommandBuffer()!
    let e = b.makeComputeCommandEncoder()!
    f(e)
    e.endEncoding()
    b.commit()
    b.waitUntilCompleted()
    if let error = b.error {
      print("gpu", error)
      exit(1)
    }
  }
  run { e in
    e.setComputePipelineState(settling)
    e.setBytes(&u, length: MemoryLayout<U>.stride, index: 0)
    e.setBuffer(eyes, offset: 0, index: 1)
    e.dispatchThreads(
      MTLSize(width: 2, height: 1, depth: 1),
      threadsPerThreadgroup: MTLSize(width: 2, height: 1, depth: 1))
  }
  let q = eyes.contents().bindMemory(to: SIMD4<Float>.self, capacity: 4)
  let v = { (i: Int) in V(q[i].x, q[i].y, q[i].z) }
  u.eyeA = v(0)
  u.toA = v(1)
  u.eyeB = v(2)
  u.toB = v(3)
  var done = 0
  var k: Int32 = 0
  while done < spp {
    let now = min(4, spp - done)
    var pass = SIMD2<Int32>(k, Int32(now))
    run { e in
      e.setComputePipelineState(drawing)
      e.setBytes(&u, length: MemoryLayout<U>.stride, index: 0)
      e.setBuffer(acc, offset: 0, index: 1)
      e.setBytes(&pass, length: 8, index: 2)
      e.dispatchThreads(
        MTLSize(width: n, height: n, depth: 1),
        threadsPerThreadgroup: MTLSize(width: 8, height: 8, depth: 1))
    }
    done += now
    k += 1
  }
  let a = acc.contents().bindMemory(to: SIMD4<Float>.self, capacity: n * n)
  var out = [UInt8](repeating: 0, count: n * n * 4)
  for i in 0..<n * n {
    let c = a[i]
    if c.w <= 0 { continue }
    for j in 0..<3 {
      var l = c[j] / c.w * 0.62
      l = l * (1 + l * 0.18) / (1 + l * 0.42)
      out[i * 4 + j] = UInt8(pow(min(max(l, 0), 1), 1 / 2.2) * 255 + 0.5)
    }
    out[i * 4 + 3] = UInt8(min(c.w / Float(spp), 1) * 255 + 0.5)
  }
  return out
}
func save(_ out: [UInt8], _ n: Int, _ path: String) {
  let data = CGDataProvider(data: Data(out) as CFData)!
  let image = CGImage(
    width: n, height: n, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: n * 4,
    space: CGColorSpace(name: CGColorSpace.sRGB)!,
    bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue), provider: data, decode: nil,
    shouldInterpolate: false, intent: .defaultIntent)!
  let to = CGImageDestinationCreateWithURL(
    URL(fileURLWithPath: path) as CFURL, UTType.png.identifier as CFString, 1, nil)!
  CGImageDestinationAddImage(to, image, nil)
  CGImageDestinationFinalize(to)
}
/// The picture above its own coverage, so that it can be packed as a photograph.
func packed(_ p: [UInt8], _ n: Int, _ quality: Float) -> Data {
  var two = [UInt8](repeating: 255, count: n * n * 8)
  for i in 0..<n * n {
    let a = Int(p[i * 4 + 3])
    for j in 0..<3 {
      two[i * 4 + j] = UInt8((Int(p[i * 4 + j]) * a + 127) / 255)
      two[(n * n + i) * 4 + j] = UInt8(a)
    }
  }
  let image = CGImage(
    width: n, height: n * 2, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: n * 4,
    space: CGColorSpaceCreateDeviceRGB(),
    bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
    provider: CGDataProvider(data: Data(two) as CFData)!, decode: nil, shouldInterpolate: false,
    intent: .defaultIntent)!
  let out = NSMutableData()
  let to = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil)!
  CGImageDestinationAddImage(
    to, image,
    [kCGImageDestinationLossyCompressionQuality: quality, kCGImageMetadataShouldExcludeXMP: true]
      as CFDictionary)
  CGImageDestinationFinalize(to)
  return out as Data
}
/// About how far a point goes between two poses, in points of the picture.
func far(_ a: Pose, _ b: Pose) -> Float {
  let k: [Float] = [
    0.55, 0.55, 0.3, 1, 1, 0.5, 0.5, 1.2, 0.7, 1.2, 1, 1, 0.35, 0.6, 0.09, 0.06, 0.16, 0.9,
  ]
  return zip(zip(a, b), k).map { abs($0.0 - $0.1) * $1 }.reduce(0, +) * 392 / 2.36
}
/// The poses of a way that are worth a picture, with the moment of each.
func keys(_ all: [Pose], _ step: Float) -> [(Int, Pose)] {
  var out: [(Int, Pose)] = []
  var last = all[0]
  for (i, p) in all.enumerated().dropFirst()
  where far(p, last) > step && far(p, all.last!) > step * 0.4 {
    out.append((i, p))
    last = p
  }
  return out
}
let kinds = ["pip", "puff", "pebble", "kite"]
let coats = ["snow", "robin", "tit", "finch"]
func whose(_ s: String) -> (Int, Int) {
  let p = s.split(separator: "-").map(String.init)
  return (kinds.firstIndex(of: p[0])!, p.count > 1 ? coats.firstIndex(of: p[1])! : 0)
}
let arg = CommandLine.arguments
switch arg.count > 1 ? arg[1] : "" {
case "still":  // still <who> <state> <px> <spp> <out> [small]
  let (w, c) = whose(arg[2])
  let t = Date()
  let small = arg.count > 7 ? Float(arg[7])! : 1
  render(
    uniforms(
      w, c, poses[w][states.firstIndex(of: arg[3])!], Int(arg[4])!, small: small, bare: small > 1),
    Int(arg[5])!, arg[6])
  print(arg[2], arg[3], String(format: "%.1f s", -t.timeIntervalSinceNow))
case "way":  // way <who> <from> <to> <px> <spp> <dir>
  let (w, c) = whose(arg[2])
  let all = way(w, states.firstIndex(of: arg[3])!, states.firstIndex(of: arg[4])!)
  for (i, p) in all.enumerated() {
    render(
      uniforms(w, c, p, Int(arg[5])!), Int(arg[6])!, "\(arg[7])/\(String(format: "%03d", i)).png")
  }
  print(arg[2], arg[3], arg[4], all.count)
case "pack":  // pack <who> <out>
  let (w, c) = whose(arg[2])
  var list: [(UInt16, UInt16, Data)] = []
  for s in 0..<5 {
    list.append((0, UInt16(s), packed(trace(uniforms(w, c, poses[w][s], 392), 400), 392, 0.8)))
  }
  for s in 0..<5 {
    list.append(
      (
        1, UInt16(s),
        packed(
          trace(uniforms(w, c, poses[w][s], 96, small: w == 1 ? 1.5 : 1.45, bare: true), 900), 96,
          0.92)
      ))
  }
  list.append(
    (
      2, 0,
      packed(
        trace(uniforms(w, c, poses[w][0], 112, small: w == 1 ? 1.3 : 1, bare: true), 700), 112, 0.92)
    ))
  for s in 1..<5 {
    let all = way(w, 0, s)
    for (i, p) in keys(all, 2.2) {
      list.append(
        (UInt16(2 + s), UInt16(i * 1000 / 60), packed(trace(uniforms(w, c, p, 392), 96), 392, 0.2)))
    }
    list.append((UInt16(2 + s), UInt16(all.count * 1000 / 60), Data()))
  }
  var out = Data("ZCR1".utf8)
  let put = { (v: UInt32) in withUnsafeBytes(of: v.littleEndian) { out.append(contentsOf: $0) } }
  put(UInt32(list.count))
  for (k, at, d) in list {
    put(UInt32(k) | UInt32(at) << 16)
    put(UInt32(d.count))
  }
  for l in list { out.append(l.2) }
  try! out.write(to: URL(fileURLWithPath: arg[3]))
  print(arg[2], list.count, out.count)
default:
  print(
    "still <who> <state> <px> <samples> <out> [near]\nway <who> <from> <to> <px> <samples> <dir>\npack <who> <out>"
  )
}
