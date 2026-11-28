// Model.js - Data structures and helpers for Pixel Buds Pro 2

var NOISE_OFF = "off"
var NOISE_ANC = "active"
var NOISE_TRANSPARENCY = "aware"
var NOISE_ADAPTIVE = "adaptive"
var NOISE_UNKNOWN = ""

var LEVEL_UNKNOWN = -1

var GLYPH_CHECK = "✓"

var EQ_PRESETS = [
  { id: "balanced", label: "Balanced", bands: [0.0, 0.0, 0.0, 0.0, 0.0] },
  { id: "heavy_bass", label: "Heavy Bass", bands: [4.0, 3.0, 0.0, 0.0, 0.0] },
  { id: "light_bass", label: "Light Bass", bands: [2.0, 2.0, 0.0, 0.0, 0.0] },
  { id: "vocal_boost", label: "Vocal", bands: [0.0, 0.0, 3.0, 2.0, 0.0] },
  { id: "clarity", label: "Clarity", bands: [-2.0, -1.0, 0.0, 2.0, 3.0] }
]

function defaultPod() {
  return { level: LEVEL_UNKNOWN, charging: false, inEar: false, inCase: false }
}

function defaultEq() {
  return { lowBass: 0.0, bass: 0.0, mid: 0.0, treble: 0.0, upperTreble: 0.0 }
}

function defaultGestureControl() {
  return { left: "anc", right: "anc" }
}

function defaultAncLoop() {
  return { active: true, aware: true, adaptive: false, off: true }
}

function defaultDeviceInfo() {
  return {
    fwCase: "",
    fwLeft: "",
    fwRight: "",
    serialCase: "",
    serialLeft: "",
    serialRight: ""
  }
}

function defaultHearingWellness() {
  return {
    liveDb: LEVEL_UNKNOWN,
    avgDb: LEVEL_UNKNOWN,
    peakDb: LEVEL_UNKNOWN,
    weeklyAvgDb: LEVEL_UNKNOWN,
    dailyHistory: [],
    status: "idle",
    listeningSecsToday: 0,
    loudSecsToday: 0,
    dailyDosePercent: 0
  }
}

function defaultStatus() {
  return {
    ok: false,
    lastError: "",
    connected: false,
    deviceName: "Pixel Buds Pro 2",
    modelName: "Google Pixel Buds Pro 2",
    mac: "",
    left: defaultPod(),
    right: defaultPod(),
    caseBattery: { level: LEVEL_UNKNOWN, charging: false, lastKnown: false, timestamp: 0, stale: false },
    combinedBattery: LEVEL_UNKNOWN,
    noiseMode: NOISE_UNKNOWN,
    hearingWellness: defaultHearingWellness(),
    deviceInfo: defaultDeviceInfo(),
    settings: {
      speech_detection: false,
      ohd: false,
      multipoint: false,
      gestures: false,
      volume_eq: false,
      volume_exposure_notifications: true,
      mono: false,
      auto_ota: true,
      balance: 0,
      eq: defaultEq(),
      gestureControl: defaultGestureControl(),
      ancLoop: defaultAncLoop()
    }
  }
}

function noiseModeName(mode) {
  if (mode === NOISE_ANC) return "Noise Cancellation"
  if (mode === NOISE_TRANSPARENCY) return "Transparency"
  if (mode === NOISE_ADAPTIVE) return "Adaptive Audio"
  if (mode === NOISE_OFF) return "Off"
  return "Unknown"
}

function gestureActionName(action) {
  if (action === "anc") return "Noise Control"
  if (action === "assistant") return "Assistant"
  return action || "Noise Control"
}

function gestureActionShort(action) {
  if (action === "anc") return "ANC"
  if (action === "assistant") return "Assistant"
  return action || "ANC"
}

function eqPresetName(eq) {
  if (!eq) return "Balanced"
  var vals = [eq.lowBass || 0, eq.bass || 0, eq.mid || 0, eq.treble || 0, eq.upperTreble || 0]
  for (var i = 0; i < EQ_PRESETS.length; i++) {
    var p = EQ_PRESETS[i]
    var match = true
    for (var j = 0; j < 5; j++) {
      if (Math.abs(vals[j] - p.bands[j]) > 0.15) {
        match = false
        break
      }
    }
    if (match) return p.label
  }
  return "Custom"
}

function formatEqDb(val) {
  var v = Math.round((val || 0) * 10) / 10
  if (v > 0) return "+" + v.toFixed(1)
  if (v < 0) return v.toFixed(1)
  return "0.0"
}

function formatBalance(val) {
  var v = Math.round(val || 0)
  if (v === 0) return "Center"
  if (v < 0) return "L " + Math.abs(v) + "%"
  return "R " + v + "%"
}

function ancLoopCount(loop) {
  if (!loop) return 0
  return (loop.active ? 1 : 0) + (loop.aware ? 1 : 0) + (loop.adaptive ? 1 : 0) + (loop.off ? 1 : 0)
}

function formatTimeAgo(timestampSecs) {
  if (!timestampSecs || timestampSecs <= 0) return ""
  var nowSecs = Math.floor(Date.now() / 1000)
  var diff = Math.max(0, nowSecs - timestampSecs)
  if (diff < 60) return "just now"
  var mins = Math.floor(diff / 60)
  if (mins < 60) return mins + "m ago"
  var hours = Math.floor(mins / 60)
  if (hours < 24) return hours + "h ago"
  var days = Math.floor(hours / 24)
  return days + "d ago"
}

function levelText(level) {
  if (level === undefined || level === null || level < 0) return "--"
  return level + "%"
}

function levelFraction(level) {
  if (level === undefined || level === null || level < 0) return 0.0
  return Math.max(0.0, Math.min(1.0, level / 100.0))
}

function dbText(db) {
  if (db === undefined || db === null || db < 0) return "-- dB"
  return db + " dB"
}

function dbFraction(db) {
  if (db === undefined || db === null || db < 0) return 0.0
  return Math.max(0.0, Math.min(1.0, db / 100.0))
}

function hearingStatusLabel(hw) {
  if (!hw || hw.liveDb === undefined || hw.liveDb < 0) return "Idle"
  if (hw.liveDb >= 80) return "Loud (>80 dB)"
  if (hw.liveDb >= 75) return "Moderate"
  return "Safe (<80 dB)"
}

function formatDurationShort(secs) {
  if (!secs || secs <= 0) return "0m"
  if (secs < 60) return secs + "s"
  var mins = Math.floor(secs / 60)
  if (mins < 60) return mins + "m"
  var hours = Math.floor(mins / 60)
  var remMins = mins % 60
  return remMins > 0 ? (hours + "h " + remMins + "m") : (hours + "h")
}

function podMeta(pod) {
  if (!pod || pod.level === LEVEL_UNKNOWN) return ""
  if (pod.lastKnown) {
    var timeStr = formatTimeAgo(pod.timestamp)
    var label = timeStr ? "Last known · " + timeStr : "Last known"
    return pod.charging ? "Charging · " + label : label
  }
  if (pod.charging) return "Charging"
  if (pod.inCase) return "In case"
  if (pod.inEar) return "In ear"
  return "Out of ear"
}

function parseStatus(raw) {
  var status = defaultStatus()
  if (!raw || typeof raw !== "string" || raw.trim() === "") {
    status.lastError = "No status data"
    return status
  }
  try {
    var data = JSON.parse(raw)
    status.ok = data.ok === true
    status.connected = data.connected === true
    status.lastError = data.error || ""
    if (data.device_name) status.deviceName = data.device_name
    if (data.model_name) status.modelName = data.model_name
    if (data.mac) status.mac = data.mac

    if (data.battery) {
      if (data.battery.left) {
        status.left.level = data.battery.left.level !== undefined ? data.battery.left.level : LEVEL_UNKNOWN
        status.left.charging = data.battery.left.charging === true
        status.left.inEar = data.battery.left.in_ear === true
        status.left.inCase = data.battery.left.in_case === true
      }
      if (data.battery.right) {
        status.right.level = data.battery.right.level !== undefined ? data.battery.right.level : LEVEL_UNKNOWN
        status.right.charging = data.battery.right.charging === true
        status.right.inEar = data.battery.right.in_ear === true
        status.right.inCase = data.battery.right.in_case === true
      }
      if (data.battery.case) {
        status.caseBattery.level = data.battery.case.level !== undefined ? data.battery.case.level : LEVEL_UNKNOWN
        status.caseBattery.charging = data.battery.case.charging === true
        status.caseBattery.lastKnown = data.battery.case.last_known === true
        status.caseBattery.timestamp = data.battery.case.timestamp || 0
        status.caseBattery.stale = data.battery.case.stale === true
      }
      if (data.battery.combined !== undefined) {
        status.combinedBattery = data.battery.combined
      }
    }

    if (data.noise_mode) status.noiseMode = data.noise_mode

    if (data.settings) {
      var s = data.settings
      status.settings = {
        speech_detection: s.speech_detection === true,
        ohd: s.ohd === true,
        multipoint: s.multipoint === true,
        gestures: s.gestures === true,
        volume_eq: s.volume_eq === true,
        volume_exposure_notifications: s.volume_exposure_notifications !== false,
        mono: s.mono === true,
        auto_ota: s.auto_ota !== false,
        balance: s.balance !== undefined ? s.balance : 0,
        eq: s.eq ? {
          lowBass: s.eq.low_bass !== undefined ? s.eq.low_bass : 0.0,
          bass: s.eq.bass !== undefined ? s.eq.bass : 0.0,
          mid: s.eq.mid !== undefined ? s.eq.mid : 0.0,
          treble: s.eq.treble !== undefined ? s.eq.treble : 0.0,
          upperTreble: s.eq.upper_treble !== undefined ? s.eq.upper_treble : 0.0
        } : defaultEq(),
        gestureControl: s.gesture_control ? {
          left: s.gesture_control.left || "anc",
          right: s.gesture_control.right || "anc"
        } : defaultGestureControl(),
        ancLoop: s.anc_loop ? {
          active: s.anc_loop.active !== false,
          aware: s.anc_loop.aware !== false,
          adaptive: s.anc_loop.adaptive === true,
          off: s.anc_loop.off !== false
        } : defaultAncLoop()
      }
    }

    if (data.hearing_wellness) {
      var hw = data.hearing_wellness
      status.hearingWellness = {
        liveDb: hw.live_db !== undefined ? hw.live_db : LEVEL_UNKNOWN,
        avgDb: hw.avg_db !== undefined ? hw.avg_db : LEVEL_UNKNOWN,
        peakDb: hw.peak_db !== undefined ? hw.peak_db : LEVEL_UNKNOWN,
        weeklyAvgDb: hw.weekly_avg_db !== undefined ? hw.weekly_avg_db : LEVEL_UNKNOWN,
        dailyHistory: Array.isArray(hw.daily_history) ? hw.daily_history : [],
        status: hw.status || "idle",
        listeningSecsToday: hw.listening_secs_today || 0,
        loudSecsToday: hw.loud_secs_today || 0,
        dailyDosePercent: hw.daily_dose_percent || 0
      }
    }

    if (data.device_info) {
      var di = data.device_info
      status.deviceInfo = {
        fwCase: di.fw_case || "",
        fwLeft: di.fw_left || "",
        fwRight: di.fw_right || "",
        serialCase: di.serial_case || "",
        serialLeft: di.serial_left || "",
        serialRight: di.serial_right || ""
      }
    }
  } catch (e) {
    status.lastError = "JSON parse error: " + e.message
  }
  return status
}

function elideError(text) {
  if (!text) return ""
  var s = String(text).trim()
  return s.length > 120 ? s.substring(0, 117) + "..." : s
}
