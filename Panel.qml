import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Model.js" as Model

Panel {
  id: root
  moduleName: "pixel-buds"
  ipcTarget: "pixel-buds"

  property int cursorIndex: 0
  property bool cursorActive: false
  property bool findConfirmOpen: false
  property string pendingFindSide: ""

  property bool eqExpanded: false
  property bool touchExpanded: false
  property bool deviceInfoExpanded: false

  readonly property bool hideWhenDisconnected: setting("hideWhenDisconnected", true) === true
  readonly property color foreground: bar ? bar.foreground : Commons.Color.foreground
  readonly property color urgent: bar ? bar.urgent : Commons.Color.urgent
  readonly property color dim: Qt.darker(foreground, 1.55)
  readonly property color barIconColor: service.connected ? foreground : dim
  readonly property string fontFamily: bar ? bar.fontFamily : Style.font.family
  readonly property int lowBatteryPercent: 20

  readonly property var cursorRows: {
    var rows = []
    if (service.hasDevice) {
      rows.push("feat:volume_exposure_notifications")
      rows.push("mode:active")
      rows.push("mode:aware")
      rows.push("mode:adaptive")
      rows.push("mode:off")
      rows.push("section:eq")
      if (eqExpanded) {
        rows.push("feat:volume_eq")
        rows.push("feat:mono")
      }
      rows.push("feat:speech_detection")
      rows.push("feat:ohd")
      rows.push("feat:multipoint")
      rows.push("feat:gestures")
      rows.push("section:touch")
      rows.push("find:left")
      rows.push("find:right")
      rows.push("find:both")
      rows.push("section:info")
      if (deviceInfoExpanded) {
        rows.push("feat:auto_ota")
      }
    }
    return rows
  }

  readonly property string cursorRow: cursorRows.length === 0
    ? ""
    : cursorRows[Math.max(0, Math.min(cursorIndex, cursorRows.length - 1))]

  function rowHasCursor(name) {
    return cursorActive && cursorRow === name
  }

  function moveCursor(dy) {
    cursorActive = true
    if (cursorRows.length === 0) return
    cursorIndex = Math.max(0, Math.min(cursorRows.length - 1, cursorIndex + dy))
  }

  function activateCursor() {
    if (cursorRow.indexOf("mode:") === 0) {
      service.setNoiseMode(cursorRow.substring(5))
    } else if (cursorRow.indexOf("feat:") === 0) {
      service.toggleSetting(cursorRow.substring(5))
    } else if (cursorRow.indexOf("find:") === 0) {
      requestFind(cursorRow.substring(5))
    } else if (cursorRow === "section:eq") {
      eqExpanded = !eqExpanded
    } else if (cursorRow === "section:touch") {
      touchExpanded = !touchExpanded
    } else if (cursorRow === "section:info") {
      deviceInfoExpanded = !deviceInfoExpanded
    }
  }

  function requestFind(side) {
    if (!service.hasDevice) return
    if (service.findingSide === side) {
      service.stopFind()
      return
    }
    pendingFindSide = side
    findConfirmOpen = true
  }

  function cancelFindConfirm() {
    findConfirmOpen = false
    pendingFindSide = ""
    Qt.callLater(function () { keyCatcher.forceActiveFocus() })
  }

  function confirmFind() {
    var side = pendingFindSide
    findConfirmOpen = false
    pendingFindSide = ""
    if (side) service.find(side)
    Qt.callLater(function () { keyCatcher.forceActiveFocus() })
  }

  visible: !hideWhenDisconnected || service.connected || service.installing
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  onOpenedChanged: {
    if (opened) {
      cursorActive = false
      cursorIndex = 0
      findConfirmOpen = false
      pendingFindSide = ""
      if (panelFlick) panelFlick.contentY = 0
      service.refresh()
      Qt.callLater(function () { keyCatcher.forceActiveFocus() })
    } else {
      service.stopFind()
    }
  }

  Service {
    id: service
    settings: root.settings
  }

  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    iconComponent: Component {
      PixelBudsIcon {
        iconSize: Style.bar.iconSize
        color: root.barIconColor
        opacity: service.connected ? 1.0 : 0.45
      }
    }
    tooltipText: {
      if (service.installing) return "Pixel Buds Pro 2 (Installing bridge…)"
      if (!service.connected) return "Pixel Buds Pro 2 (Disconnected)"
      var parts = [service.deviceName, " ("]
      if (service.leftPod.level >= 0) parts.push(service.leftPod.level + "% · ")
      if (service.caseBattery.level >= 0 && !service.caseBattery.stale) {
        var caseText = "Case " + service.caseBattery.level + "%"
        if (service.caseBattery.lastKnown) caseText += " (cached)"
        parts.push(caseText + " · ")
      }
      if (service.hearingWellness && service.hearingWellness.liveDb >= 0) {
        parts.push(service.hearingWellness.liveDb + " dB · ")
      }
      parts.push(Model.noiseModeName(service.noiseMode) + ")")
      return parts.join("")
    }
    onPressed: function (b) {
      if (b === Qt.RightButton) service.cycleNoiseMode()
      else root.toggle()
    }
  }

  KeyboardPanel {
    id: panel
    anchorItem: button
    owner: root
    bar: root.bar
    open: root.opened
    focusTarget: keyCatcher
    contentWidth: panel.fittedContentWidth(Style.space(388))
    contentHeight: panel.fittedContentHeight(column.implicitHeight + Style.space(24), Style.space(780))

    PanelKeyCatcher {
      id: keyCatcher
      anchors.fill: parent
      onMoveRequested: function (dx, dy) {
        if (root.findConfirmOpen) return
        if (!root.cursorActive) { root.cursorActive = true; return }
        if (dy !== 0) root.moveCursor(dy)
      }
      onActivateRequested: {
        if (root.findConfirmOpen) return
        if (root.cursorActive) root.activateCursor()
      }
      onCloseRequested: {
        if (root.findConfirmOpen) { root.cancelFindConfirm(); return }
        root.close()
      }
      onTextKey: function (t) {
        if (root.findConfirmOpen) return
        var key = String(t).toLowerCase()
        if (key === "r") service.refresh()
        else if (!service.hasDevice) return
        else if (key === "n") service.setNoiseMode(Model.NOISE_ANC)
        else if (key === "t") service.setNoiseMode(Model.NOISE_TRANSPARENCY)
        else if (key === "a") service.setNoiseMode(Model.NOISE_ADAPTIVE)
        else if (key === "o") service.setNoiseMode(Model.NOISE_OFF)
        else if (key === "f") {
          if (service.finding) service.stopFind()
          else root.requestFind("both")
        }
      }

      Flickable {
        id: panelFlick
        anchors.fill: parent
        contentWidth: width
        contentHeight: column.implicitHeight + Style.space(16)
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.VerticalFlick
        interactive: contentHeight > height
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        Column {
          id: column
          width: panelFlick.width
          spacing: Style.space(12)

          PanelHero {
            width: parent.width
            title: service.connected ? service.deviceName : "Pixel Buds Pro 2"
            meta: service.installing
              ? "Installing bridge…"
              : (service.connected ? Model.noiseModeName(service.noiseMode) : "Disconnected")
            detail: service.connected && service.leftPod.level >= 0 ? service.leftPod.level + "%" : ""
            foreground: root.foreground
            fontFamily: root.fontFamily
            iconOpacity: service.connected ? 1.0 : 0.5
            iconComponent: Component {
              Item {
                width: Style.font.display * 1.3
                height: Style.font.display * 1.3
                PixelBudsIcon {
                  anchors.centerIn: parent
                  iconSize: Style.font.display * 1.25
                  color: service.connected ? Commons.Color.accent : root.dim
                }
              }
            }
          }

          Text {
            textFormat: Text.PlainText
            visible: service.actionStatus !== "" || service.lastError !== ""
            width: parent.width
            text: service.actionStatus !== "" ? service.actionStatus : service.lastError
            color: root.urgent
            font.family: root.fontFamily
            font.pixelSize: Style.font.bodySmall
            wrapMode: Text.WordWrap
          }

          // Battery section
          Column {
            visible: service.hasBattery
            width: parent.width
            spacing: Style.space(10)

            PanelSectionHeader {
              text: "BATTERY"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }

            Column {
              width: parent.width
              spacing: Style.space(6)

              PodRow {
                width: parent.width
                label: "Left"
                pod: service.leftPod
              }
              PodRow {
                width: parent.width
                label: "Right"
                pod: service.rightPod
              }
              PodRow {
                width: parent.width
                label: "Case"
                pod: service.caseBattery
              }
            }
          }

          PanelSeparator {
            visible: service.hasBattery && service.hasDevice
            foreground: root.foreground
          }

          // Hearing Wellness section
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(10)

            PanelSectionHeader {
              text: "HEARING WELLNESS"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }

            Column {
              width: parent.width
              spacing: Style.space(6)

              RowLayout {
                width: parent.width
                spacing: Style.space(8)

                Text {
                  text: "Exposure"
                  color: root.foreground
                  opacity: 0.75
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.bodySmall
                  Layout.preferredWidth: Math.max(Style.space(48), implicitWidth + Style.space(8))
                }

                Rectangle {
                  id: dbTrack
                  Layout.fillWidth: true
                  Layout.alignment: Qt.AlignVCenter
                  implicitHeight: Style.space(6)
                  radius: height / 2
                  color: Qt.darker(root.foreground, 3.2)

                  Rectangle {
                    width: dbTrack.width * Model.dbFraction(service.hearingWellness ? service.hearingWellness.liveDb : Model.LEVEL_UNKNOWN)
                    height: parent.height
                    radius: parent.radius
                    color: (service.hearingWellness && service.hearingWellness.liveDb >= 80)
                      ? root.urgent
                      : Commons.Color.accent
                  }

                  // 80 dB safe limit threshold marker
                  Rectangle {
                    x: dbTrack.width * 0.8 - 1
                    y: -Style.space(2)
                    width: 2
                    height: dbTrack.height + Style.space(4)
                    radius: 1
                    color: root.foreground
                    opacity: 0.45
                  }
                }

                Text {
                  text: Model.dbText(service.hearingWellness ? service.hearingWellness.liveDb : Model.LEVEL_UNKNOWN)
                  color: (service.hearingWellness && service.hearingWellness.liveDb >= 80)
                    ? root.urgent
                    : root.foreground
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.bodySmall
                  horizontalAlignment: Text.AlignRight
                  Layout.preferredWidth: Style.space(46)
                }

                Text {
                  text: Model.hearingStatusLabel(service.hearingWellness)
                  color: (service.hearingWellness && service.hearingWellness.liveDb >= 80)
                    ? root.urgent
                    : root.dim
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.caption
                  elide: Text.ElideRight
                  Layout.preferredWidth: Math.max(Style.space(98), implicitWidth)
                }
              }

              Text {
                width: parent.width
                leftPadding: Style.space(8)
                text: {
                  var hw = service.hearingWellness
                  if (!hw || (hw.listeningSecsToday <= 0 && hw.avgDb < 0 && hw.weeklyAvgDb < 0)) {
                    return "Today: No active listening recorded yet (80 dB safe limit)"
                  }
                  var parts = []
                  if (hw.avgDb >= 0) parts.push("Today Avg " + hw.avgDb + " dB")
                  if (hw.peakDb >= 0) parts.push("Peak " + hw.peakDb + " dB")
                  if (hw.weeklyAvgDb >= 0) parts.push("7d Avg " + hw.weeklyAvgDb + " dB")
                  if (hw.listeningSecsToday > 0) parts.push(Model.formatDurationShort(hw.listeningSecsToday))
                  if (hw.loudSecsToday > 0) parts.push("Loud " + Model.formatDurationShort(hw.loudSecsToday))
                  return parts.join(" · ")
                }
                color: root.dim
                font.family: root.fontFamily
                font.pixelSize: Style.font.caption
                wrapMode: Text.WordWrap
              }

              FeatureRow {
                width: parent.width
                key: "volume_exposure_notifications"
                title: "Loud Sound Alerts"
                subtitle: "Warn when sound exposure exceeds 80 dB"
                checked: service.volumeExposureNotifications
              }
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Noise Control section
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(10)

            PanelSectionHeader {
              text: "NOISE CONTROL"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }

            Column {
              width: parent.width
              spacing: Style.space(4)

              ModeRow {
                width: parent.width
                mode: Model.NOISE_ANC
                label: "Noise Cancellation"
                shortcut: "N"
              }
              ModeRow {
                width: parent.width
                mode: Model.NOISE_TRANSPARENCY
                label: "Transparency"
                shortcut: "T"
              }
              ModeRow {
                width: parent.width
                mode: Model.NOISE_ADAPTIVE
                label: "Adaptive Audio"
                shortcut: "A"
              }
              ModeRow {
                width: parent.width
                mode: Model.NOISE_OFF
                label: "Off"
                shortcut: "O"
              }
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Equalizer & Sound section (collapsible)
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(8)

            CollapsibleHeader {
              width: parent.width
              sectionKey: "section:eq"
              title: "SOUND & EQUALIZER"
              summary: {
                var p = Model.eqPresetName(service.eq)
                var bal = service.balance !== 0 ? (" · " + Model.formatBalance(service.balance)) : ""
                return p + bal
              }
              expanded: root.eqExpanded
              onToggled: root.eqExpanded = !root.eqExpanded
            }

            Column {
              visible: root.eqExpanded
              width: parent.width
              spacing: Style.space(10)

              // EQ Preset Chips
              Flow {
                width: parent.width
                spacing: Style.space(6)

                Repeater {
                  model: Model.EQ_PRESETS
                  delegate: ChipButton {
                    required property var modelData
                    label: modelData.label
                    active: Model.eqPresetName(service.eq) === modelData.label
                    onClicked: service.setEq(
                      modelData.bands[0],
                      modelData.bands[1],
                      modelData.bands[2],
                      modelData.bands[3],
                      modelData.bands[4]
                    )
                  }
                }
              }

              // 5-Band EQ Sliders
              Column {
                width: parent.width
                spacing: Style.space(4)

                EqBandRow {
                  width: parent.width
                  label: "Low Bass"
                  bandKey: "lowBass"
                  value: service.eq ? (service.eq.lowBass || 0) : 0
                }
                EqBandRow {
                  width: parent.width
                  label: "Bass"
                  bandKey: "bass"
                  value: service.eq ? (service.eq.bass || 0) : 0
                }
                EqBandRow {
                  width: parent.width
                  label: "Mid"
                  bandKey: "mid"
                  value: service.eq ? (service.eq.mid || 0) : 0
                }
                EqBandRow {
                  width: parent.width
                  label: "Treble"
                  bandKey: "treble"
                  value: service.eq ? (service.eq.treble || 0) : 0
                }
                EqBandRow {
                  width: parent.width
                  label: "Upper Treble"
                  bandKey: "upperTreble"
                  value: service.eq ? (service.eq.upperTreble || 0) : 0
                }
              }

              // Left / Right Audio Balance
              Column {
                width: parent.width
                spacing: Style.space(2)

                RowLayout {
                  width: parent.width
                  spacing: Style.space(8)

                  Text {
                    text: "Audio Balance"
                    color: root.foreground
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.bodySmall
                    Layout.fillWidth: true
                  }

                  Text {
                    text: Model.formatBalance(service.balance)
                    color: service.balance === 0 ? root.dim : Commons.Color.accent
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.caption
                    font.bold: service.balance !== 0
                  }

                  Text {
                    visible: service.balance !== 0
                    text: "Reset"
                    color: root.dim
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.caption
                    font.underline: true
                    MouseArea {
                      anchors.fill: parent
                      cursorShape: Qt.PointingHandCursor
                      onClicked: service.setBalance(0)
                    }
                  }
                }

                RowLayout {
                  width: parent.width
                  spacing: Style.space(6)

                  Text {
                    text: "L"
                    color: root.dim
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.caption
                    font.bold: true
                  }

                  PanelSlider {
                    Layout.fillWidth: true
                    bar: root.bar
                    minimum: -100
                    maximum: 100
                    step: 5
                    integer: true
                    tickCount: 3
                    value: service.balance
                    onReleased: function (val) {
                      service.setBalance(val)
                    }
                  }

                  Text {
                    text: "R"
                    color: root.dim
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.caption
                    font.bold: true
                  }
                }
              }

              FeatureRow {
                width: parent.width
                key: "volume_eq"
                title: "Volume EQ"
                subtitle: "Dynamically adjust frequencies at low volume"
                checked: service.volumeEq
              }

              FeatureRow {
                width: parent.width
                key: "mono"
                title: "Mono Audio"
                subtitle: "Combine left and right channels into both earbuds"
                checked: service.mono
              }
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Features / Toggles section
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(10)

            PanelSectionHeader {
              text: "FEATURES"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }

            Column {
              width: parent.width
              spacing: Style.space(6)

              FeatureRow {
                width: parent.width
                key: "speech_detection"
                title: "Conversation Awareness"
                subtitle: "Auto-transparency when speaking"
                checked: service.speechDetection
              }

              FeatureRow {
                width: parent.width
                key: "ohd"
                title: "In-Ear Detection"
                subtitle: "Auto-pause when earbuds are removed"
                checked: service.ohd
              }

              FeatureRow {
                width: parent.width
                key: "multipoint"
                title: "Multipoint Audio"
                subtitle: "Seamless switching between paired devices"
                checked: service.multipoint
              }

              FeatureRow {
                width: parent.width
                key: "gestures"
                title: "Touch Gestures"
                subtitle: "Tap, swipe, and hold controls on earbuds"
                checked: service.gestures
              }
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Touch & Hold Controls section (collapsible)
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(8)

            CollapsibleHeader {
              width: parent.width
              sectionKey: "section:touch"
              title: "TOUCH & HOLD CONTROLS"
              summary: "L: " + Model.gestureActionShort(service.gestureControl ? service.gestureControl.left : "anc")
                + " · R: " + Model.gestureActionShort(service.gestureControl ? service.gestureControl.right : "anc")
              expanded: root.touchExpanded
              onToggled: root.touchExpanded = !root.touchExpanded
            }

            Column {
              visible: root.touchExpanded
              width: parent.width
              spacing: Style.space(10)

              GestureBudRow {
                width: parent.width
                label: "Left Bud Hold"
                currentAction: service.gestureControl ? service.gestureControl.left : "anc"
                onSelected: function (act) {
                  service.setGestureControl(act, service.gestureControl ? service.gestureControl.right : "anc")
                }
              }

              GestureBudRow {
                width: parent.width
                label: "Right Bud Hold"
                currentAction: service.gestureControl ? service.gestureControl.right : "anc"
                onSelected: function (act) {
                  service.setGestureControl(service.gestureControl ? service.gestureControl.left : "anc", act)
                }
              }

              Column {
                width: parent.width
                spacing: Style.space(6)

                Text {
                  text: "Noise Control Cycle (min 2 modes)"
                  color: root.dim
                  font.family: root.fontFamily
                  font.pixelSize: Style.font.caption
                }

                Flow {
                  width: parent.width
                  spacing: Style.space(6)

                  ChipButton {
                    label: "ANC"
                    active: service.ancLoop ? service.ancLoop.active === true : true
                    onClicked: service.toggleAncLoopMode("active")
                  }
                  ChipButton {
                    label: "Transparency"
                    active: service.ancLoop ? service.ancLoop.aware === true : true
                    onClicked: service.toggleAncLoopMode("aware")
                  }
                  ChipButton {
                    label: "Adaptive"
                    active: service.ancLoop ? service.ancLoop.adaptive === true : false
                    onClicked: service.toggleAncLoopMode("adaptive")
                  }
                  ChipButton {
                    label: "Off"
                    active: service.ancLoop ? service.ancLoop.off === true : true
                    onClicked: service.toggleAncLoopMode("off")
                  }
                }
              }
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Find My Buds section
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(10)

            PanelSectionHeader {
              text: "FIND MY BUDS"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }

            Text {
              width: parent.width
              text: service.finding
                ? "Playing locating chime. Click again to stop."
                : "Plays a locator chime to help find misplaced earbuds. Do not use while earbuds are in your ears."
              color: root.dim
              font.family: root.fontFamily
              font.pixelSize: Style.font.caption
              wrapMode: Text.WordWrap
            }

            FindRow {
              width: parent.width
              label: "Left Bud"
              side: "left"
            }
            FindRow {
              width: parent.width
              label: "Right Bud"
              side: "right"
            }
            FindRow {
              width: parent.width
              label: "Both Buds"
              side: "both"
            }
          }

          PanelSeparator {
            visible: service.hasDevice
            foreground: root.foreground
          }

          // Device Info section (collapsible)
          Column {
            visible: service.hasDevice
            width: parent.width
            spacing: Style.space(8)

            CollapsibleHeader {
              width: parent.width
              sectionKey: "section:info"
              title: "DEVICE INFO"
              summary: {
                var di = service.deviceInfo
                if (di && di.fwLeft) return "FW " + di.fwLeft
                if (di && di.fwRight) return "FW " + di.fwRight
                if (di && di.fwCase) return "FW " + di.fwCase
                return service.mac || ""
              }
              expanded: root.deviceInfoExpanded
              onToggled: root.deviceInfoExpanded = !root.deviceInfoExpanded
            }

            Column {
              visible: root.deviceInfoExpanded
              width: parent.width
              spacing: Style.space(6)

              InfoRow {
                width: parent.width
                label: "Left Firmware"
                value: (service.deviceInfo && service.deviceInfo.fwLeft) || "Unavailable"
              }
              InfoRow {
                width: parent.width
                label: "Right Firmware"
                value: (service.deviceInfo && service.deviceInfo.fwRight) || "Unavailable"
              }
              InfoRow {
                width: parent.width
                label: "Case Firmware"
                value: (service.deviceInfo && service.deviceInfo.fwCase) || "Unavailable"
              }
              InfoRow {
                width: parent.width
                visible: !!(service.deviceInfo && service.deviceInfo.serialLeft)
                label: "Left Serial"
                value: (service.deviceInfo && service.deviceInfo.serialLeft) || ""
              }
              InfoRow {
                width: parent.width
                visible: !!(service.deviceInfo && service.deviceInfo.serialRight)
                label: "Right Serial"
                value: (service.deviceInfo && service.deviceInfo.serialRight) || ""
              }
              InfoRow {
                width: parent.width
                visible: !!(service.deviceInfo && service.deviceInfo.serialCase)
                label: "Case Serial"
                value: (service.deviceInfo && service.deviceInfo.serialCase) || ""
              }
              InfoRow {
                width: parent.width
                visible: service.mac !== ""
                label: "Bluetooth MAC"
                value: service.mac
              }

              FeatureRow {
                width: parent.width
                key: "auto_ota"
                title: "Auto Firmware Updates"
                subtitle: "Allow automatic updates when earbuds are idle"
                checked: service.autoOta
              }
            }
          }

          Item {
            width: parent.width
            height: Style.space(14)
          }
        }
      }

      ConfirmDialog {
        id: findConfirm
        anchors.fill: parent
        opened: root.findConfirmOpen
        message: "Locating chimes can be loud. Please ensure earbuds are NOT in your ears before ringing."
        confirmText: "Ring"
        cancelText: "Cancel"
        onConfirmed: root.confirmFind()
        onCanceled: root.cancelFindConfirm()
      }
    }
  }

  // --- Reusable Component Definitions ---

  component CollapsibleHeader: Item {
    id: collHeader
    property string sectionKey: ""
    property string title: ""
    property string summary: ""
    property bool expanded: false
    signal toggled()

    implicitHeight: Style.space(28)
    readonly property bool hovered: rowHasCursor(sectionKey) || headerMouse.containsMouse

    Rectangle {
      anchors.fill: parent
      radius: Style.cornerRadius
      color: collHeader.hovered ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.08) : "transparent"
    }

    RowLayout {
      anchors.fill: parent
      anchors.leftMargin: Style.space(4)
      anchors.rightMargin: Style.space(6)
      spacing: Style.space(8)

      Text {
        text: collHeader.title
        color: root.foreground
        opacity: 0.72
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        font.bold: true
        font.letterSpacing: 1.1
      }

      Item { Layout.fillWidth: true }

      Text {
        textFormat: Text.PlainText
        visible: collHeader.summary !== ""
        text: collHeader.summary
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
        Layout.maximumWidth: Style.space(150)
      }

      Text {
        text: collHeader.expanded ? "▾" : "▸"
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.bodySmall
      }
    }

    MouseArea {
      id: headerMouse
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: collHeader.toggled()
    }
  }

  component ChipButton: Rectangle {
    id: chip
    property string label: ""
    property bool active: false
    signal clicked()

    implicitWidth: chipText.implicitWidth + Style.space(16)
    implicitHeight: Style.space(26)
    radius: Style.cornerRadius
    color: active
      ? Qt.rgba(Commons.Color.accent.r, Commons.Color.accent.g, Commons.Color.accent.b, 0.22)
      : (chipMouse.containsMouse ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.1) : Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.05))
    border.width: 1
    border.color: active
      ? Commons.Color.accent
      : Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.15)

    Text {
      id: chipText
      anchors.centerIn: parent
      text: chip.label
      color: chip.active ? Commons.Color.accent : root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      font.bold: chip.active
    }

    MouseArea {
      id: chipMouse
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: chip.clicked()
    }
  }

  component EqBandRow: RowLayout {
    id: eqRow
    property string label: ""
    property string bandKey: ""
    property real value: 0.0
    spacing: Style.space(8)

    Text {
      text: eqRow.label
      color: root.foreground
      opacity: 0.8
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      Layout.preferredWidth: Style.space(76)
    }

    PanelSlider {
      id: eqSlider
      Layout.fillWidth: true
      bar: root.bar
      minimum: -6.0
      maximum: 6.0
      step: 0.5
      tickCount: 3
      value: eqRow.value
      onReleased: function (val) {
        service.setEqBand(eqRow.bandKey, val)
      }
    }

    Text {
      text: Model.formatEqDb(eqSlider.dragging ? eqSlider.liveValue : eqRow.value)
      color: Math.abs(eqRow.value) > 0.05 ? Commons.Color.accent : root.dim
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      horizontalAlignment: Text.AlignRight
      Layout.preferredWidth: Style.space(34)
    }
  }

  component GestureBudRow: RowLayout {
    id: gestRow
    property string label: ""
    property string currentAction: "anc"
    signal selected(string action)
    spacing: Style.space(8)

    Text {
      text: gestRow.label
      color: root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.bodySmall
      Layout.fillWidth: true
    }

    Row {
      spacing: Style.space(6)
      ChipButton {
        label: "Noise Control"
        active: gestRow.currentAction === "anc"
        onClicked: gestRow.selected("anc")
      }
      ChipButton {
        label: "Assistant"
        active: gestRow.currentAction === "assistant"
        onClicked: gestRow.selected("assistant")
      }
    }
  }

  component InfoRow: RowLayout {
    id: infoRow
    property string label: ""
    property string value: ""
    spacing: Style.space(8)

    Text {
      text: infoRow.label
      color: root.dim
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      Layout.fillWidth: true
    }

    Text {
      textFormat: Text.PlainText
      text: infoRow.value
      color: root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      horizontalAlignment: Text.AlignRight
      elide: Text.ElideMiddle
      Layout.maximumWidth: Style.space(180)
    }
  }

  component PodRow: Item {
    id: podRow
    property string label: ""
    property var pod: Model.defaultPod()
    property string meta: ""

    readonly property bool isLastKnown: pod && pod.lastKnown === true
    readonly property string metaText: meta !== "" ? meta : Model.podMeta(pod)
    readonly property bool low: pod && pod.level !== Model.LEVEL_UNKNOWN
      && pod.level <= root.lowBatteryPercent && !pod.charging

    implicitHeight: podLayout.implicitHeight

    RowLayout {
      id: podLayout
      anchors.left: parent.left
      anchors.right: parent.right
      spacing: Style.space(8)

      Text {
        text: podRow.label
        color: root.foreground
        opacity: 0.75
        font.family: root.fontFamily
        font.pixelSize: Style.font.bodySmall
        Layout.preferredWidth: Math.max(Style.space(48), implicitWidth + Style.space(8))
      }

      Rectangle {
        id: meterTrack
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignVCenter
        implicitHeight: Style.space(6)
        radius: height / 2
        color: Qt.darker(root.foreground, 3.2)

        Rectangle {
          width: meterTrack.width * Model.levelFraction(podRow.pod ? podRow.pod.level : Model.LEVEL_UNKNOWN)
          height: parent.height
          radius: parent.radius
          color: podRow.low ? root.urgent : (podRow.isLastKnown ? Qt.lighter(Commons.Color.accent, 1.1) : Commons.Color.accent)
          opacity: podRow.isLastKnown ? 0.75 : 1.0
        }
      }

      Text {
        text: Model.levelText(podRow.pod ? podRow.pod.level : Model.LEVEL_UNKNOWN)
        color: root.foreground
        opacity: podRow.isLastKnown ? 0.85 : 1.0
        font.family: root.fontFamily
        font.pixelSize: Style.font.bodySmall
        horizontalAlignment: Text.AlignRight
        Layout.preferredWidth: Style.space(38)
      }

      Text {
        text: podRow.metaText !== "" ? podRow.metaText : (podRow.pod && podRow.pod.level === Model.LEVEL_UNKNOWN ? "Dock to read" : "")
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
        Layout.preferredWidth: Math.max(Style.space(110), implicitWidth)
      }
    }
  }

  component ModeRow: Item {
    property string mode: ""
    property string label: ""
    property string shortcut: ""
    implicitHeight: Style.space(36)
    readonly property bool selected: service.noiseMode === mode
    readonly property bool hovered: rowHasCursor("mode:" + mode)

    Rectangle {
      anchors.fill: parent
      radius: Style.cornerRadius
      color: hovered ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.08) : "transparent"
    }

    Row {
      anchors.left: parent.left
      anchors.leftMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(8)

      Text {
        text: label
        color: root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.body
      }

      Text {
        visible: shortcut !== ""
        text: "[" + shortcut + "]"
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
      }
    }

    Text {
      visible: selected
      anchors.right: parent.right
      anchors.rightMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      text: Model.GLYPH_CHECK
      color: Commons.Color.accent
      font.family: root.fontFamily
      font.pixelSize: Style.font.body
      font.bold: true
    }

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      onClicked: service.setNoiseMode(mode)
    }
  }

  component FeatureRow: Item {
    id: featRow
    property string key: ""
    property string title: ""
    property string subtitle: ""
    property bool checked: false
    implicitHeight: Style.space(42)
    readonly property bool hovered: rowHasCursor("feat:" + key)

    Rectangle {
      anchors.fill: parent
      radius: Style.cornerRadius
      color: hovered ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.08) : "transparent"
    }

    Column {
      anchors.left: parent.left
      anchors.leftMargin: Style.space(8)
      anchors.right: toggleSwitch.left
      anchors.rightMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)

      Text {
        text: featRow.title
        color: root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.body
      }
      Text {
        visible: featRow.subtitle !== ""
        text: featRow.subtitle
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
      }
    }

    ToggleSwitch {
      id: toggleSwitch
      anchors.right: parent.right
      anchors.rightMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      checked: featRow.checked
      interactive: false
      foreground: root.foreground
      accent: Commons.Color.accent
    }

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      onClicked: service.toggleSetting(featRow.key)
    }
  }

  component FindRow: Item {
    property string label: ""
    property string side: ""
    implicitHeight: Style.space(36)
    readonly property bool active: service.findingSide === side
    readonly property bool hovered: rowHasCursor("find:" + side)

    Rectangle {
      anchors.fill: parent
      radius: Style.cornerRadius
      color: hovered ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.08) : "transparent"
    }

    Text {
      anchors.left: parent.left
      anchors.leftMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      text: label
      color: root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.body
    }

    Text {
      anchors.right: parent.right
      anchors.rightMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      text: active ? "Stop" : "Ring"
      color: active ? root.urgent : Commons.Color.accent
      font.family: root.fontFamily
      font.pixelSize: Style.font.bodySmall
      font.bold: true
    }

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      onClicked: root.requestFind(side)
    }
  }
}
