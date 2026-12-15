import AppKit
import SwiftUI

// The stand-alone app icon and these layers come from examples/identity.rs.
@MainActor enum Brand {
  static func layer(_ name: String) -> NSImage {
    let url = Bundle.main.resourceURL?.appendingPathComponent("brand/" + name + ".png")
    return url.flatMap(NSImage.init(contentsOf:)) ?? NSImage(
      contentsOfFile: "assets/brand/" + name + ".png") ?? NSImage(size: .init(width: 1, height: 1))
  }
  static let icon = layer("groundrise")
  static let sun = layer("sun")
  static let reflection = layer("reflection")
  static let sky = layer("sky")
}
struct Horizon: Shape {
  func path(in r: CGRect) -> Path {
    var p = Path()
    p.move(to: .zero)
    p.addLine(to: CGPoint(x: r.maxX, y: 0))
    p.addLine(to: CGPoint(x: r.maxX, y: r.height * 0.439))
    p.addLine(to: CGPoint(x: 0, y: r.height * 0.572))
    p.closeSubpath()
    return p
  }
}
struct Sunrise: View {
  let a: Appearance
  let level: Float
  var body: some View {
    ZStack {
      Image(nsImage: Brand.sun).resizable().interpolation(.high)
        .offset(y: a.size * (1 - a.sun) * 0.28 - CGFloat(level) * 1.2)
        .mask(Horizon())
      Image(nsImage: Brand.reflection).resizable().interpolation(.high)
        .scaleEffect(x: a.reflection, y: 0.38 + a.sun * 0.62, anchor: UnitPoint(x: 0.5, y: 0.5))
    }.frame(width: a.size, height: a.size)
  }
}
struct Glass: View {
  let focused: Bool
  var sky: Double = 0
  private var outline: RoundedRectangle {
    RoundedRectangle(cornerRadius: 21 - 10.75 * sky, style: .continuous)
  }
  var body: some View {
    outline.fill(.ultraThinMaterial)
      .overlay(
        outline.fill(
          LinearGradient(
            colors: [
              Color(red: 0.16, green: 0.15, blue: 0.19),
              Color(red: 0.075, green: 0.075, blue: 0.09),
              Color(red: 0.11, green: 0.105, blue: 0.14),
            ], startPoint: .top, endPoint: .bottom)
        ).opacity(0.965)
      )
      .overlay(Image(nsImage: Brand.sky).resizable().opacity(sky).clipShape(outline))
      .overlay(
        outline.stroke(
          LinearGradient(
            colors: [
              .white.opacity(0.64), .orange.opacity(focused ? 0.4 : 0.16), .white.opacity(0.10),
              .purple.opacity(0.28), .white.opacity(0.48),
            ], startPoint: .topLeading, endPoint: .bottomTrailing), lineWidth: 0.9)
      )
      .shadow(color: .black.opacity(0.19), radius: 6, y: 3)
      .shadow(color: .black.opacity(0.12), radius: 1, y: 1)
  }
}
