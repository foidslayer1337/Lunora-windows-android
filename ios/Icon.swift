import AppKit

let fm = FileManager.default
let dir = URL(fileURLWithPath: "Sources/Assets.xcassets/AppIcon.appiconset", isDirectory: true)
try fm.createDirectory(at: dir, withIntermediateDirectories: true)
let info = ["version": 1, "author": "xcode"] as [String:Any]
func write(_ json: [String: Any], in folder: URL) throws {
    try JSONSerialization.data(withJSONObject: json).write(to: folder.appendingPathComponent("Contents.json"))
}
try write(["info":info], in: dir.deletingLastPathComponent())
var images = [[String:String]]()
func render(_ pixels: Int, _ file: URL) throws {
    let space = CGColorSpaceCreateDeviceRGB()
    let ctx = CGContext(data:nil,width:pixels,height:pixels,bitsPerComponent:8,bytesPerRow:0,space:space,
                        bitmapInfo:CGImageAlphaInfo.noneSkipLast.rawValue)!
    let k = CGFloat(pixels)/108
    ctx.translateBy(x: 0, y: CGFloat(pixels))
    ctx.scaleBy(x:k, y:-k)
    let gradient = CGGradient(colorsSpace:space, colors:[CGColor(red:0.14,green:0.34,blue:0.35,alpha:1),
        CGColor(red:0.04,green:0.09,blue:0.18,alpha:1)] as CFArray, locations:nil)!
    ctx.drawLinearGradient(gradient,start:.zero,end:CGPoint(x:108,y:108),options:[])
    ctx.translateBy(x:-17,y:-17)
    ctx.scaleBy(x:1.32,y:1.32)
    func move(_ x:CGFloat,_ y:CGFloat){ctx.move(to:CGPoint(x:x,y:y))}
    func line(_ x:CGFloat,_ y:CGFloat){ctx.addLine(to:CGPoint(x:x,y:y))}
    func c(_ a:CGFloat,_ b:CGFloat,_ d:CGFloat,_ e:CGFloat,_ x:CGFloat,_ y:CGFloat){
        ctx.addCurve(to:CGPoint(x:x,y:y),control1:CGPoint(x:a,y:b),control2:CGPoint(x:d,y:e))
    }
    ctx.setFillColor(red:0.76,green:1,blue:0.9,alpha:1)
    move(61,29); c(45,31,38,46,44,58); c(50,70,63,74,77,66); c(70,79,52,82,40,74)
    c(25,65,24,47,35,36); c(42,29,52,26,61,29); ctx.fillPath()
    ctx.setFillColor(red:0.67,green:0.86,blue:1,alpha:1)
    move(60,42); line(75,38); line(75,56); c(75,61,66,64,64,59); c(62,55,67,51,71,52)
    line(71,45); line(64,47); line(64,61); c(64,66,55,69,53,64); c(51,60,56,56,60,57); ctx.fillPath()
    try NSBitmapImageRep(cgImage:ctx.makeImage()!).representation(using:.png,properties:[:])!.write(to:file)
}
for (idiom,sizes,scales) in [("iphone",[20.0,29,40,60],[2,3]),("ipad",[20.0,29,40,76],[1,2]),
                             ("ipad",[83.5],[2]),("ios-marketing",[1024.0],[1])] {
    for s in sizes {
        for scale in scales {
            let size = String(format:"%g",s)
            let file = "\(idiom)-\(size)@\(scale)x.png"
            try render(Int(s*Double(scale)),dir.appendingPathComponent(file))
            images.append(["size":"\(size)x\(size)","idiom":idiom,"scale":"\(scale)x","filename":file])
        }
    }
}
try write(["images":images,"info":info], in: dir)
