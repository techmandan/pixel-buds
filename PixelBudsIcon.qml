import QtQuick
import QtQuick.Shapes
import qs.Commons
import qs.Commons as Commons

Item {
  id: root

  property real iconSize: Style.font.icon
  property color color: Commons.Color.foreground

  width: iconSize
  height: iconSize
  implicitWidth: iconSize
  implicitHeight: iconSize

  Shape {
    id: shape
    anchors.fill: parent
    preferredRendererType: Shape.CurveRenderer
    fillMode: Shape.PreserveAspectFit
    horizontalAlignment: Shape.AlignHCenter
    verticalAlignment: Shape.AlignVCenter
    antialiasing: true

    // Closed Pixel Buds Pro 2 pebble case lid (352x448 tight vector space)
    ShapePath {
      strokeWidth: 0
      strokeColor: "transparent"
      fillColor: root.color
      PathSvg {
        path: "M 16 146 C 8 146 5 141 7 133 C 26 54 88 0 176 0 C 264 0 326 54 345 133 C 347 141 344 146 336 146 Z"
      }
    }

    // Closed Pixel Buds Pro 2 pebble case body with status LED cutout
    ShapePath {
      strokeWidth: 0
      strokeColor: "transparent"
      fillColor: root.color
      fillRule: ShapePath.OddEvenFill
      PathSvg {
        path: "M 12 164 L 340 164 C 348 164 352 170 352 178 C 356 304 298 448 176 448 C 54 448 -4 304 0 178 C 0 170 4 164 12 164 Z M 176 209 C 184.28 209 191 215.72 191 224 C 191 232.28 184.28 239 176 239 C 167.72 239 161 232.28 161 224 C 161 215.72 167.72 209 176 209 Z"
      }
    }
  }
}
