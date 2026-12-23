// Can a sandboxed worker compile and run GPU code? Usage: metal <profile>
import Darwin
import Metal
typealias Init = @convention(c) (UnsafePointer<CChar>, UInt64, UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32
let sandboxInit = unsafeBitCast(dlsym(UnsafeMutableRawPointer(bitPattern: -2), "sandbox_init"), to: Init.self)
if CommandLine.arguments.count > 1 { precondition(sandboxInit(CommandLine.arguments[1], 0, nil) == 0) }
guard let device = MTLCreateSystemDefaultDevice() else { print("no GPU device"); exit(1) }
do {
    let source = "#include <metal_stdlib>\nusing namespace metal; kernel void f(device float *x [[buffer(0)]], uint i [[thread_position_in_grid]]) { x[i] = x[i] * 2 + 1; }"
    let pipeline = try device.makeComputePipelineState(function: device.makeLibrary(source: source, options: nil).makeFunction(name: "f")!)
    let buffer = device.makeBuffer(bytes: [Float](repeating: 3, count: 64), length: 256)!
    let commands = device.makeCommandQueue()!.makeCommandBuffer()!, encoder = commands.makeComputeCommandEncoder()!
    encoder.setComputePipelineState(pipeline); encoder.setBuffer(buffer, offset: 0, index: 0)
    encoder.dispatchThreads(MTLSize(width: 64, height: 1, depth: 1), threadsPerThreadgroup: MTLSize(width: 8, height: 1, depth: 1))
    encoder.endEncoding(); commands.commit(); commands.waitUntilCompleted()
    print("GPU \(device.name), result", buffer.contents().load(as: Float.self), "(expected 7.0)", commands.error.map { "\($0)" } ?? "")
} catch { print("GPU code failed:", error); exit(1) }
