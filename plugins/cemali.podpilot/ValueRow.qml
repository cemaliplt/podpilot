pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.Commons
import "Model.js" as Model

ControlRow {
  id: valueRow
  property string label: ""
  property string value: ""
  // A chevron says the row opens a list; it points down while the list is open.
  property bool expandable: false
  property bool expanded: false

  signal activated()

  implicitHeight: valueLabel.implicitHeight + Style.spacing.rowPaddingX

  MouseArea {
    anchors.fill: parent
    hoverEnabled: true
    cursorShape: Qt.PointingHandCursor
    onPositionChanged: function (mouse) { valueRow.pointed(valueRow, mouse) }
    onPressed: valueRow.pointed(valueRow, null)
    onClicked: valueRow.activated()
  }

  RowLayout {
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.verticalCenter: parent.verticalCenter
    anchors.leftMargin: Style.spacing.controlPaddingX
    anchors.rightMargin: Style.spacing.controlPaddingX
    spacing: Style.spacing.rowGap

    Text {
      textFormat: Text.PlainText
      id: valueLabel
      Layout.fillWidth: true
      text: valueRow.label
      color: valueRow.colors.foreground
      font.family: Style.font.family
      font.pixelSize: Style.font.body
      elide: Text.ElideRight
    }

    Text {
      textFormat: Text.PlainText
      text: valueRow.value
      color: valueRow.colors.quiet
      font.family: Style.font.family
      font.pixelSize: Style.font.bodySmall
      elide: Text.ElideRight
    }

    Text {
      textFormat: Text.PlainText
      visible: valueRow.expandable
      Layout.alignment: Qt.AlignVCenter
      text: Model.GLYPH_CHEVRON
      color: valueRow.colors.quiet
      font.family: Style.font.family
      font.pixelSize: Style.font.body
      rotation: valueRow.expanded ? 0 : -90
      Behavior on rotation { NumberAnimation { duration: Style.duration(160); easing.type: Easing.OutCubic } }
    }
  }
}
