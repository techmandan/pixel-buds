import QtQuick
import Quickshell
import Quickshell.Io
import "Model.js" as Model

Item {
  id: root

  property var settings: ({})
  property bool daemonReachable: false
  property bool connected: false
  property string deviceName: "Pixel Buds Pro 2"
  property string modelName: "Google Pixel Buds Pro 2"
  property string mac: ""

  property var leftPod: Model.defaultPod()
  property var rightPod: Model.defaultPod()
  property var caseBattery: ({ level: Model.LEVEL_UNKNOWN, charging: false, lastKnown: false, timestamp: 0, stale: false })
  property int combinedBattery: Model.LEVEL_UNKNOWN

  property string noiseMode: Model.NOISE_ANC

  property bool speechDetection: false
  property bool ohd: false
  property bool multipoint: false
  property bool gestures: false
  property bool volumeEq: false
  property bool volumeExposureNotifications: true
  property bool mono: false
  property bool autoOta: true
  property int balance: 0
  property var eq: Model.defaultEq()
  property var gestureControl: Model.defaultGestureControl()
  property var ancLoop: Model.defaultAncLoop()
  property var hearingWellness: Model.defaultHearingWellness()
  property var deviceInfo: Model.defaultDeviceInfo()

  property string lastError: ""
  property string actionStatus: ""
  property string findingSide: ""
  property bool bootstrapped: false
  property bool installing: false
  property bool bridgeReady: false

  readonly property bool hasDevice: connected
  readonly property bool finding: findingSide !== ""
  readonly property bool hasBattery: daemonReachable
    && (leftPod.level !== Model.LEVEL_UNKNOWN
      || rightPod.level !== Model.LEVEL_UNKNOWN
      || caseBattery.level !== Model.LEVEL_UNKNOWN
      || combinedBattery !== Model.LEVEL_UNKNOWN)

  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME")
    || Quickshell.env("HOME") + "/.local/state")
  readonly property string statePath: stateDir + "/pixel-buds/status.json"

  readonly property string pluginDir: {
    var path = Qt.resolvedUrl(".").toString()
    if (path.indexOf("file://") === 0) path = path.slice(7)
    if (path.length > 1 && path.charAt(path.length - 1) === "/")
      path = path.slice(0, path.length - 1)
    return path
  }
  readonly property string bridge: pluginDir + "/bin/pixel-buds"

  function setting(name, fallback) {
    var value = settings ? settings[name] : undefined
    return value === undefined || value === null ? fallback : value
  }

  function refresh() {
    stateFile.reload()
    if (bridgeReady && connected && !commandProcess.running && !pollProcess.running) {
      pollProcess.running = true
    }
  }

  function applyLine(raw) {
    var status = Model.parseStatus(raw)
    if (!status.ok) {
      daemonReachable = false
      connected = false
      lastError = status.lastError
      return
    }
    daemonReachable = true
    lastError = ""
    connected = status.connected
    if (!status.connected) return

    deviceName = status.deviceName
    modelName = status.modelName
    mac = status.mac

    leftPod = status.left
    rightPod = status.right
    caseBattery = status.caseBattery
    combinedBattery = status.combinedBattery

    noiseMode = status.noiseMode
    hearingWellness = status.hearingWellness || Model.defaultHearingWellness()
    deviceInfo = status.deviceInfo || Model.defaultDeviceInfo()

    if (status.settings) {
      speechDetection = status.settings.speech_detection === true
      ohd = status.settings.ohd === true
      multipoint = status.settings.multipoint === true
      gestures = status.settings.gestures === true
      volumeEq = status.settings.volume_eq === true
      volumeExposureNotifications = status.settings.volume_exposure_notifications !== false
      mono = status.settings.mono === true
      autoOta = status.settings.auto_ota !== false
      balance = status.settings.balance !== undefined ? status.settings.balance : 0
      eq = status.settings.eq || Model.defaultEq()
      gestureControl = status.settings.gestureControl || Model.defaultGestureControl()
      ancLoop = status.settings.ancLoop || Model.defaultAncLoop()
    }
  }

  Component.onCompleted: {
    ensureInstalled()
  }

  function ensureInstalled() {
    if (bootstrapProcess.running) return
    bootstrapped = true
    installIndicatorTimer.restart()
    bootstrapProcess.running = true
  }

  function stateGone() {
    daemonReachable = false
    connected = false
    lastError = ""
    if (!bootstrapped && !bootstrapProcess.running) {
      ensureInstalled()
    }
  }

  function setNoiseMode(mode) {
    if (noiseMode === mode && !commandProcess.running) return
    noiseMode = mode
    _sendCmd(["set", "anc", mode])
  }

  function cycleNoiseMode() {
    _sendCmd(["cycle-anc"])
  }

  function toggleSetting(key) {
    var curVal = false
    if (key === "speech_detection") curVal = speechDetection
    else if (key === "ohd") curVal = ohd
    else if (key === "multipoint") curVal = multipoint
    else if (key === "gestures") curVal = gestures
    else if (key === "volume_eq") curVal = volumeEq
    else if (key === "volume_exposure_notifications") curVal = volumeExposureNotifications
    else if (key === "mono") curVal = mono
    else if (key === "auto_ota") curVal = autoOta

    var newVal = !curVal
    if (key === "speech_detection") speechDetection = newVal
    else if (key === "ohd") ohd = newVal
    else if (key === "multipoint") multipoint = newVal
    else if (key === "gestures") gestures = newVal
    else if (key === "volume_eq") volumeEq = newVal
    else if (key === "volume_exposure_notifications") volumeExposureNotifications = newVal
    else if (key === "mono") mono = newVal
    else if (key === "auto_ota") autoOta = newVal

    _sendCmd(["set", key, newVal ? "true" : "false"])
  }

  function setEq(lowBass, bass, mid, treble, upperTreble) {
    var clamp = function(v) { return Math.max(-6.0, Math.min(6.0, Math.round(v * 2) / 2)) }
    var next = {
      lowBass: clamp(lowBass),
      bass: clamp(bass),
      mid: clamp(mid),
      treble: clamp(treble),
      upperTreble: clamp(upperTreble)
    }
    eq = next
    _sendCmd([
      "set-eq",
      next.lowBass.toFixed(1),
      next.bass.toFixed(1),
      next.mid.toFixed(1),
      next.treble.toFixed(1),
      next.upperTreble.toFixed(1)
    ])
  }

  function setEqBand(bandKey, value) {
    var cur = eq || Model.defaultEq()
    var next = {
      lowBass: cur.lowBass || 0,
      bass: cur.bass || 0,
      mid: cur.mid || 0,
      treble: cur.treble || 0,
      upperTreble: cur.upperTreble || 0
    }
    next[bandKey] = value
    setEq(next.lowBass, next.bass, next.mid, next.treble, next.upperTreble)
  }

  function setBalance(val) {
    var clamped = Math.max(-100, Math.min(100, Math.round(val)))
    balance = clamped
    _sendCmd(["set-balance", String(clamped)])
  }

  function setGestureControl(leftAction, rightAction) {
    var next = { left: leftAction, right: rightAction }
    gestureControl = next
    _sendCmd(["set-gesture-control", leftAction, rightAction])
  }

  function toggleAncLoopMode(modeKey) {
    var cur = ancLoop || Model.defaultAncLoop()
    var next = {
      active: cur.active === true,
      aware: cur.aware === true,
      adaptive: cur.adaptive === true,
      off: cur.off === true
    }
    next[modeKey] = !next[modeKey]
    if (Model.ancLoopCount(next) < 2) {
      actionStatus = "Keep at least two Noise Control modes in the cycle"
      actionStatusTimer.restart()
      return
    }
    ancLoop = next
    _sendCmd([
      "set-anc-loop",
      next.active ? "true" : "false",
      next.aware ? "true" : "false",
      next.adaptive ? "true" : "false",
      next.off ? "true" : "false"
    ])
  }

  function find(side) {
    if (!bridgeReady) return
    if (findingSide === side) {
      stopFind()
      return
    }
    findingSide = side
    findProcess.command = [bridge, "find", side]
    findProcess.running = true
  }

  function stopFind() {
    findingSide = ""
    if (!bridgeReady) return
    stopProcess.command = [bridge, "stop-find"]
    stopProcess.running = true
  }

  function _sendCmd(args) {
    if (!bridgeReady) return
    var cmd = [bridge]
    for (var i = 0; i < args.length; i++) cmd.push(args[i])
    commandProcess.command = cmd
    commandProcess.running = true
  }

  Timer {
    id: actionStatusTimer
    interval: 2500
    repeat: false
    onTriggered: root.actionStatus = ""
  }

  FileView {
    id: stateFile
    path: root.statePath
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.applyLine(text())
    onLoadFailed: root.stateGone()
  }

  Process {
    id: commandProcess
    running: false
    command: []
    stderr: StdioCollector { id: commandErr; waitForEnd: true }
    onExited: function (exitCode) {
      if (exitCode !== 0) {
        root.refresh()
        root.actionStatus = Model.elideError(commandErr.text || "Command failed")
        actionStatusTimer.restart()
      } else {
        root.refresh()
      }
    }
  }

  Process {
    id: findProcess
    running: false
    command: []
    stderr: StdioCollector { id: findErr; waitForEnd: true }
    onExited: function (exitCode) {
      root.findingSide = ""
      if (exitCode !== 0) {
        root.actionStatus = Model.elideError(findErr.text || "Could not play locating tone")
        actionStatusTimer.restart()
      }
    }
  }

  Process {
    id: stopProcess
    running: false
    command: []
  }

  Process {
    id: pollProcess
    running: false
    command: [bridge, "poll"]
    onExited: function (exitCode) {
      stateFile.reload()
    }
  }

  Timer {
    id: installIndicatorTimer
    interval: 400
    repeat: false
    onTriggered: {
      if (bootstrapProcess.running) root.installing = true
    }
  }

  Process {
    id: bootstrapProcess
    running: false
    command: [root.pluginDir + "/setup", "--ensure"]
    stderr: StdioCollector { id: bootstrapErr; waitForEnd: true }
    onExited: function (exitCode) {
      installIndicatorTimer.stop()
      root.installing = false
      if (exitCode !== 0) {
        root.bridgeReady = false
        root.lastError = Model.elideError(bootstrapErr.text || "Automatic setup failed")
      } else {
        root.bridgeReady = true
        root.lastError = ""
      }
      stateFile.reload()
    }
  }
}
