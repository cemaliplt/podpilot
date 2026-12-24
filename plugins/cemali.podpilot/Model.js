// No QML imports on purpose, so every function here runs in a plain JS harness.

var NOISE_OFF = 0
var NOISE_ANC = 1
var NOISE_TRANSPARENCY = 2
var NOISE_ADAPTIVE = 3

var LID_OPEN = 0
var LID_CLOSED = 1
var LID_UNKNOWN = 2

var EAR_PAUSE_ONE_OUT = 0
var EAR_PAUSE_BOTH_OUT = 1
var EAR_DISABLED = 2

// Highest schema_version this panel knows how to read.
var SUPPORTED_SCHEMA = 1

// The daemon writes level 0, available false, when unheard; the panel uses -1 for that and for an absent member.
var LEVEL_UNKNOWN = -1

// The panel's noise_mode when the document has none; the daemon starts at Off, 0.
var NOISE_UNKNOWN = -1

// A bud or the headphones at or below this, and not charging, reads as low.
var LOW_BATTERY_PERCENT = 20

// The words docs/ui-labels.md lists, which tests/ui_labels.test.js holds to the other surfaces.
var LABEL_BATTERY = "Battery"
var LABEL_BATTERY_HEALTH = "Battery health"
var LABEL_LISTENING_MODE = "Listening mode"
var LABEL_ADAPTIVE_NOISE = "Adaptive noise"
var LABEL_EAR_DETECTION = "Ear detection"
var LABEL_CONVERSATION_AWARENESS = "Conversation Awareness"
var CAPTION_CONVERSATION_AWARENESS = "Lower the volume when you start talking"
var LABEL_ONE_BUD_ANC = "One-Bud ANC"
var CAPTION_ONE_BUD_ANC = "Keep noise cancellation on with one pod in"
var LABEL_HEAD_MOUSE = "Head mouse"
var CAPTION_HEAD_MOUSE = "Turn your head to move the cursor; click your teeth to click"
var LABEL_HEADMOUSE_SENSITIVITY = "Sensitivity"
var LABEL_TEETH_CLICKS = "Teeth clicks"
var LABEL_SENSOR_SAMPLES = "Sensor samples"
var LABEL_PAUSE_WHEN_MIC = "Pause while microphone is on"
var CAPTION_PAUSE_WHEN_MIC = "The head mouse pauses itself during dictation"
var LABEL_LEFT = "Left"
var LABEL_RIGHT = "Right"
var LABEL_CASE = "Case"
var LABEL_HEADPHONES = "Headphones"
var DEFAULT_NAME = "AirPods"
var CONNECTED_TEXT = "Connected"
var NOT_CONNECTED_TEXT = "Not connected"
var DAEMON_DOWN_GUIDANCE = "Run systemctl --user start podsd to see your AirPods."

// Each choice names the behaviour it sets and every behaviour it stands for.
var BUD_EAR_CHOICES = [
  { label: "Pause when one is out", sets: EAR_PAUSE_ONE_OUT, covers: [EAR_PAUSE_ONE_OUT] },
  { label: "Pause when both are out", sets: EAR_PAUSE_BOTH_OUT, covers: [EAR_PAUSE_BOTH_OUT] },
  { label: "Never pause", sets: EAR_DISABLED, covers: [EAR_DISABLED] }
]
// A headset is taken off whole, so both pause settings pause it the same way.
var HEADSET_EAR_CHOICES = [
  { label: "Pause when removed", sets: EAR_PAUSE_ONE_OUT, covers: [EAR_PAUSE_ONE_OUT, EAR_PAUSE_BOTH_OUT] },
  { label: "Never pause", sets: EAR_DISABLED, covers: [EAR_DISABLED] }
]

// The mic words that mean audio is leaving the AirPods right now; live alone may be a linger.
var MIC_RECORDING = "recording"
var DICTATION_STREAMING = "streaming"
var MIC_CUE_TEXT = "Microphone in use"
var DICTATION_CUE_TEXT = "Dictating"

// nf-md-check U+F012C, the one candidate glyph that rendered on the box.
var GLYPH_CHECK = "\uDB80\uDD2C"
// nf-md-chevron_down U+F0140, the chevron the stock Dropdown draws.
var GLYPH_CHEVRON = "\uDB80\uDD40"

// The real file is about 1 KB; the read is capped one byte past this so an oversized file is detectable.
var MAX_STATUS_BYTES = 65536

// UTF-8 widths: below 0x80 one byte, below 0x800 two, the rest of the basic plane three.
var UTF8_ONE_BYTE_BELOW = 0x80
var UTF8_TWO_BYTES_BELOW = 0x800
var SURROGATE_FIRST = 0xD800
var SURROGATE_LAST = 0xDFFF

// A key the Rust daemon always writes and the C++ daemon never did, so its document says `pods set` exists.
var CURRENT_DAEMON_KEY = "advert_intake"

// The advert_intake word of a daemon that holds the pods' keys and cannot hear their adverts.
var ADVERT_UNAVAILABLE = "unavailable"

// Found on PATH, where setup installs it.
var SET_PROGRAM = "pods"

// Longest error the panel will show inside a row, and the cut that leaves room for the ellipsis.
var MAX_ERROR_CHARS = 140
var ELIDED_ERROR_CHARS = 137

function defaultPod() {
  return { level: LEVEL_UNKNOWN, charging: false, inEar: false }
}

// Full shape on every path, so the panel never reads undefined off a parse failure.
function defaultStatus() {
  return {
    ok: false,
    lastError: "",
    schemaVersion: 0,
    schemaTooNew: false,
    daemonCurrent: false,
    advertIntake: "",
    connected: false,
    deviceName: "",
    modelName: "",
    modelInt: 0,
    isProSeries: false,
    isHeadset: false,
    supportsNoiseOff: true,
    supportsNoiseControl: true,
    supportsAdaptive: false,
    supportsConversationalAwareness: false,
    supportsOneBudANC: false,
    noiseMode: NOISE_UNKNOWN,
    adaptiveNoiseLevel: 0,
    oneBudANC: false,
    conversationalAwareness: false,
    earDetectionBehavior: EAR_PAUSE_ONE_OUT,
    mic: "",
    micDictation: "",
    lidState: LID_UNKNOWN,
    left: defaultPod(),
    right: defaultPod(),
    healthLeft: LEVEL_UNKNOWN,
    healthRight: LEVEL_UNKNOWN,
    healthHeadset: LEVEL_UNKNOWN,
    caseBattery: { level: LEVEL_UNKNOWN, charging: false },
    headset: { level: LEVEL_UNKNOWN, charging: false }
  }
}

function intOr(value, fallback) {
  var n = parseInt(value, 10)
  return isFinite(n) ? n : fallback
}

// The daemon writes 0 for an estimate it has no watched discharge run for yet.
function healthOf(value) {
  var n = intOr(value, 0)
  return n >= 1 && n <= 100 ? n : LEVEL_UNKNOWN
}

// Sample input: healthSummary(false, 88, 87, -1) -> "Left ~88% · Right ~87%".
// The health estimate is a percentage of the charge a new pair held, so it is always approximate.
function healthSummary(isHeadset, left, right, headset) {
  if (isHeadset) return headset === LEVEL_UNKNOWN ? "" : "~" + headset + "%"
  var parts = []
  if (left !== LEVEL_UNKNOWN) parts.push(LABEL_LEFT + " ~" + left + "%")
  if (right !== LEVEL_UNKNOWN) parts.push(LABEL_RIGHT + " ~" + right + "%")
  return parts.join(" \u00b7 ")
}

// A daemon older than the capability keys sends nothing, which is not the same as false.
function boolOr(value, fallback) {
  return value === undefined ? fallback : value === true
}

function podFrom(raw) {
  var pod = defaultPod()
  if (!raw || typeof raw !== "object") return pod
  // available:false marks a missing battery reading.
  if (raw.available !== true) return pod
  pod.level = Math.max(LEVEL_UNKNOWN, Math.min(100, intOr(raw.level, LEVEL_UNKNOWN)))
  pod.charging = raw.charging === true
  pod.inEar = raw.in_ear === true
  return pod
}

// The bytes a decoded line took on disk, because the reader cuts the file at a byte count.
function utf8Length(text) {
  var bytes = 0
  for (var i = 0; i < text.length; i++) {
    var unit = text.charCodeAt(i)
    if (unit < UTF8_ONE_BYTE_BELOW) bytes += 1
    // Each half of a surrogate pair counts two, so a four byte character counts four.
    else if (unit < UTF8_TWO_BYTES_BELOW || (unit >= SURROGATE_FIRST && unit <= SURROGATE_LAST)) bytes += 2
    else bytes += 3
  }
  return bytes
}

// The whole of $XDG_STATE_HOME/pods/status.json, one line, keys sorted by QJsonObject rather than by insert order:
// {"adaptive_level_changes_total":0,"adaptive_noise_level":50,"ca_changes_total":0,
//  "case":{"available":true,"charging":false,"level":100},"connect_calls_total":0,
//  "connect_failures_total":0,"connected":true,"conversational_awareness":true,
//  "device_name":"Test’s AirPods Pro","disconnect_calls_total":0,
//  "disconnect_failures_total":0,"ear_detection_behavior":0,
//  "ear_detection_changes_total":0,"forget_calls_total":0,"is_pro_series":true,
//  "left":{"available":true,"charging":false,"in_ear":false,"level":79},
//  "lid_state":2,"model_int":11,"model_name":"AirPods Pro 3","model_number":"A3064",
//  "noise_control_changes_total":0,"noise_mode":1,"one_bud_anc_changes_total":0,
//  "one_bud_anc_mode":true,"reconnect_attempts_total":0,"reconnect_failures_total":0,
//  "reopen_calls_total":0,
//  "right":{"available":true,"charging":true,"in_ear":false,"level":100},
//  "schema_version":1,"supports_adaptive":true,"supports_conversational_awareness":true,
//  "supports_noise_control":true,"supports_noise_off":false,"supports_one_bud_anc":true}
// For an AirPods Max, the daemon sets "is_headset":true and writes "left", "right", "case" and "headset", for example "headset":{"available":true,"charging":false,"level":100}.
function parseStatus(raw) {
  var status = defaultStatus()
  if (utf8Length(String(raw || "")) > MAX_STATUS_BYTES) {
    status.lastError = "The pods status file is too large to read"
    return status
  }
  var text = String(raw || "").trim()
  if (text === "") {
    status.lastError = "The pods status file is empty"
    return status
  }

  var parsed
  try {
    parsed = JSON.parse(text)
  } catch (e) {
    status.lastError = "Could not read the pods status file"
    return status
  }
  if (!parsed || typeof parsed !== "object" || parsed.schema_version === undefined) {
    status.lastError = "The pods status file carried no schema_version"
    return status
  }

  status.schemaVersion = intOr(parsed.schema_version, 0)
  if (status.schemaVersion > SUPPORTED_SCHEMA) {
    // Newer daemon: report the version rather than draw fields we may be misreading.
    status.schemaTooNew = true
    status.lastError = "pods speaks status schema " + status.schemaVersion + ", this panel reads " + SUPPORTED_SCHEMA
    return status
  }

  status.ok = true
  status.daemonCurrent = parsed[CURRENT_DAEMON_KEY] !== undefined
  status.advertIntake = String(parsed.advert_intake || "")
  status.connected = parsed.connected === true
  status.deviceName = String(parsed.device_name || "")
  status.modelName = String(parsed.model_name || "")
  status.modelInt = intOr(parsed.model_int, 0)
  status.isProSeries = parsed.is_pro_series === true
  // Older daemons send neither key, so this stays false and the pod rows keep drawing.
  status.isHeadset = parsed.is_headset === true
  // Older daemons do not send this, and every model before the Pro 3 had Off.
  status.supportsNoiseOff = parsed.supports_noise_off !== false
  // A daemon without these keys falls back to what the panel used to gate on.
  status.supportsNoiseControl = boolOr(parsed.supports_noise_control, true)
  status.supportsAdaptive = boolOr(parsed.supports_adaptive, status.isProSeries)
  status.supportsConversationalAwareness = boolOr(parsed.supports_conversational_awareness, status.isProSeries)
  status.supportsOneBudANC = boolOr(parsed.supports_one_bud_anc, status.isProSeries)
  status.noiseMode = intOr(parsed.noise_mode, NOISE_UNKNOWN)
  status.adaptiveNoiseLevel = intOr(parsed.adaptive_noise_level, 0)
  status.oneBudANC = parsed.one_bud_anc_mode === true
  status.conversationalAwareness = parsed.conversational_awareness === true
  status.earDetectionBehavior = intOr(parsed.ear_detection_behavior, EAR_PAUSE_ONE_OUT)
  // Older daemons send neither key, which reads as an idle microphone.
  status.mic = typeof parsed.mic === "string" ? parsed.mic : ""
  status.micDictation = typeof parsed.mic_dictation === "string" ? parsed.mic_dictation : ""
  status.lidState = intOr(parsed.lid_state, LID_UNKNOWN)
  status.left = podFrom(parsed.left)
  status.right = podFrom(parsed.right)
  status.healthLeft = healthOf(parsed.health_left)
  status.healthRight = healthOf(parsed.health_right)
  status.healthHeadset = healthOf(parsed.health_headset)
  var caseRaw = podFrom(parsed["case"])
  status.caseBattery = { level: caseRaw.level, charging: caseRaw.charging }
  var headsetRaw = podFrom(parsed.headset)
  status.headset = { level: headsetRaw.level, charging: headsetRaw.charging }
  return status
}

// Sample input: {"enabled":true,"mouse":{"sensitivity_x":1.5}} -> { ok: true, enabled: true, sensitivityPercent: 150 }.
function parseHeadmouseConfig(raw) {
  var out = { ok: false, enabled: false, sensitivityPercent: 100, pauseWhenMic: true }
  var text = String(raw || "").trim()
  if (text === "") return out
  var fields
  try {
    fields = JSON.parse(text)
  } catch (e) {
    return out
  }
  if (!fields || typeof fields !== "object") return out
  out.ok = true
  out.enabled = fields.enabled === true
  out.pauseWhenMic = fields.pause_mouse_when_mic !== false
  var mouse = fields.mouse
  if (mouse && typeof mouse === "object" && typeof mouse.sensitivity_x === "number" && isFinite(mouse.sensitivity_x)) {
    out.sensitivityPercent = Math.min(300, Math.max(25, Math.round(mouse.sensitivity_x * 100)))
  }
  return out
}

// Sample input: {"samples":829,"clicks":1,"moves_px":2806,"started":true}.
function parseHeadmouseStatus(raw) {
  var out = { ok: false, started: false, samples: 0, clicks: 0, movesPx: 0 }
  var text = String(raw || "").trim()
  if (text === "") return out
  var fields
  try {
    fields = JSON.parse(text)
  } catch (e) {
    return out
  }
  if (!fields || typeof fields !== "object") return out
  out.ok = true
  out.started = fields.started === true
  out.samples = Math.max(0, intOr(fields.samples, 0))
  out.clicks = Math.max(0, intOr(fields.clicks, 0))
  out.movesPx = Math.max(0, intOr(fields.moves_px, 0))
  return out
}

// The mark the panel draws: a headset is the Max whatever else it reports, then the Pro, then the buds.
function markVariant(isHeadset, isProSeries) {
  if (isHeadset) return "max"
  if (isProSeries) return "pro"
  return "buds"
}

// The one list both the cycle and the panel rows are built from, in the order the panel draws them.
function availableModes(hasNoiseControl, hasOff, hasAdaptive) {
  // AirPods 1, 2, 3 and the plain AirPods 4 have no listening modes at all.
  if (!hasNoiseControl) return []
  var modes = []
  if (hasOff) modes.push(NOISE_OFF)
  modes.push(NOISE_TRANSPARENCY)
  if (hasAdaptive) modes.push(NOISE_ADAPTIVE)
  modes.push(NOISE_ANC)
  return modes
}

function noiseModeName(mode) {
  if (mode === NOISE_OFF) return "Off"
  if (mode === NOISE_ANC) return "Noise Cancellation"
  if (mode === NOISE_TRANSPARENCY) return "Transparency"
  if (mode === NOISE_ADAPTIVE) return "Adaptive"
  return "Unknown"
}

// What `pods set` takes, and the pods-ctl verb an older daemon takes for the same thing.
function changeOf(key, value, verb) {
  return { key: key, value: value, verb: verb }
}

// Indexed by mode; pods-ctl takes the same word after noise:.
function noiseChange(mode) {
  var values = ["off", "anc", "transparency", "adaptive"]
  if (mode < 0 || mode >= values.length) return null
  return changeOf("noise", values[mode], "noise:" + values[mode])
}

// Indexed by behaviour; pods-ctl takes the same word after ear:.
function earChange(behavior) {
  var values = ["one", "both", "off"]
  if (behavior < 0 || behavior >= values.length) return null
  return changeOf("ear_detection", values[behavior], "ear:" + values[behavior])
}

// The two switches, each with the name pods-ctl's verbs give it; values is indexed off then on.
function switchChange(key, on) {
  var keys = ["conversational_awareness", "one_bud_anc"]
  var verbNames = ["ca", "onebud"]
  var values = ["false", "true"]
  var at = keys.indexOf(key)
  if (at < 0) return null
  return changeOf(key, values[on ? 1 : 0], verbNames[at] + (on ? ":on" : ":off"))
}

function adaptiveChange(level) {
  return changeOf("adaptive_level", String(level), "adaptive:" + level)
}

// The released plugin runs [ctlPath or "pods-ctl", verb], and an older daemon gets exactly that.
function commandFor(daemonCurrent, ctlPath, change) {
  if (daemonCurrent) return [SET_PROGRAM, "set", change.key, change.value]
  return [String(ctlPath || "pods-ctl"), change.verb]
}

// One waiting change per control, sent in order, as [{ field: "oneBudANC", change, value: true }]; a newer one for a waiting control goes to the back.
function queueChange(queue, entry) {
  var next = queue.filter(function (waiting) { return waiting.field !== entry.field })
  next.push(entry)
  return next
}

// Sample holds: { noiseMode: 1, conversationalAwareness: true }, the values shown until a read reports them.
function holdChange(holds, field, value) {
  var next = {}
  for (var key in holds) next[key] = holds[key]
  next[field] = value
  return next
}

// A read shows every held value it does not report yet, and lets go of each one it does; null when none is left.
function settleHolds(status, holds) {
  if (!holds) return { status: status, holds: null }
  // A read that failed shows nothing held and lets go of nothing.
  if (!status.ok) return { status: status, holds: holds }
  var shown = {}
  for (var key in status) shown[key] = status[key]
  var left = null
  for (var field in holds) {
    if (!(field in status) || status[field] === holds[field]) continue
    shown[field] = holds[field]
    if (left === null) left = {}
    left[field] = holds[field]
  }
  return { status: shown, holds: left }
}

// A refused change lets go of its own hold, unless a newer change to the same control still waits.
function releaseHold(holds, field, queue) {
  if (!holds || queue.some(function (waiting) { return waiting.field === field })) return holds
  var left = null
  for (var key in holds) {
    if (key === field) continue
    if (left === null) left = {}
    left[key] = holds[key]
  }
  return left
}

// Only the current daemon writes advert_intake, so an older daemon's document never shows the hint.
function advertHint(status) {
  return !status.connected && status.advertIntake === ADVERT_UNAVAILABLE
}

// An unidentified model (model_int 0) hides Ear detection on every surface.
function showsEarDetection(status) {
  return status.connected && status.modelInt > 0
}

function earChoices(isHeadset) {
  return isHeadset ? HEADSET_EAR_CHOICES : BUD_EAR_CHOICES
}

function earChoiceIndex(behavior, isHeadset) {
  var choices = earChoices(isHeadset)
  for (var i = 0; i < choices.length; i++) {
    if (choices[i].covers.indexOf(behavior) >= 0) return i
  }
  return -1
}

function earDetectionName(behavior, isHeadset) {
  var at = earChoiceIndex(behavior, isHeadset)
  return at < 0 ? "Unknown" : earChoices(isHeadset)[at].label
}

// The behaviour the next press sets, wrapping; an unknown one starts at the first choice.
function nextEarBehavior(behavior, isHeadset) {
  var choices = earChoices(isHeadset)
  var at = earChoiceIndex(behavior, isHeadset)
  return choices[(at + 1) % choices.length].sets
}

// A bud or the headphones low and not charging; the case never counts.
function isLow(pod) {
  return pod.level !== LEVEL_UNKNOWN && pod.level <= LOW_BATTERY_PERCENT && !pod.charging
}

function wornPods(isHeadset, left, right, headset) {
  var pods = isHeadset ? [headset] : [left, right]
  return pods.filter(function (pod) { return pod.level !== LEVEL_UNKNOWN })
}

// The lowest worn level, or LEVEL_UNKNOWN when nothing has been heard.
function lowestLevel(isHeadset, left, right, headset) {
  var pods = wornPods(isHeadset, left, right, headset)
  if (pods.length === 0) return LEVEL_UNKNOWN
  return Math.min.apply(null, pods.map(function (pod) { return pod.level }))
}

function anyLow(isHeadset, left, right, headset) {
  return wornPods(isHeadset, left, right, headset).some(isLow)
}

// Dictation first, because it is the reason the microphone is open.
function micCue(mic, micDictation) {
  if (micDictation === DICTATION_STREAMING) return DICTATION_CUE_TEXT
  if (mic === MIC_RECORDING) return MIC_CUE_TEXT
  return ""
}

// Sample output: "AirPods Pro 2 · L 65% R 82% · Adaptive", "Not connected" or "Pods is not running".
function barTooltip(info) {
  // A right click changes the mode with the panel shut, so its refusal leads here while it lasts.
  if (info.actionStatus) return info.actionStatus
  if (!info.daemonReachable) return DAEMON_DOWN_TEXT
  if (!info.connected && !info.hasBattery) return NOT_CONNECTED_TEXT
  var parts = [info.name || "AirPods"]
  var levels = info.isHeadset
    ? [levelText(info.headset.level)]
    : [["L", info.left], ["R", info.right]]
      .filter(function (entry) { return entry[1].level !== LEVEL_UNKNOWN })
      .map(function (entry) { return entry[0] + " " + levelText(entry[1].level) })
  if (levels.length > 0 && levels[0] !== levelText(LEVEL_UNKNOWN)) parts.push(levels.join(" "))
  if (!info.connected) parts.push(NOT_CONNECTED_TEXT)
  else if (info.hasNoiseControl && info.noiseMode !== NOISE_UNKNOWN) parts.push(noiseModeName(info.noiseMode))
  return parts.join(" · ")
}

function levelText(level) {
  return level === LEVEL_UNKNOWN ? "--" : String(level) + "%"
}

// 0 to 1 for the meter; an unknown level draws an empty track rather than a full one.
function levelFraction(level) {
  if (level === LEVEL_UNKNOWN) return 0
  return Math.max(0, Math.min(100, level)) / 100
}

function lidText(lidState) {
  if (lidState === LID_OPEN) return "Open"
  if (lidState === LID_CLOSED) return "Closed"
  return ""
}

function podMeta(pod) {
  if (pod.charging) return "Charging"
  if (pod.inEar) return "In ear"
  return ""
}

var DAEMON_UNAVAILABLE = 69
var DAEMON_DOWN_TEXT = "Pods is not running"

// Collapse stderr like "Refused\nTry again\n" into one line for the panel.
function elideError(text) {
  var value = String(text || "").replace(/\s+/g, " ").trim()
  return value.length > MAX_ERROR_CHARS ? value.substring(0, ELIDED_ERROR_CHARS) + "…" : value
}

// The refusal is the first line: "That setting does not take this value.\nValues: off, anc, transparency, adaptive, cycle\n".
function refusalText(stderr) {
  return elideError(String(stderr || "").split("\n")[0])
}

function commandFailureText(exitCode, isSetProgram, stderr) {
  if (exitCode === DAEMON_UNAVAILABLE) return DAEMON_DOWN_TEXT
  return isSetProgram
    ? refusalText(stderr || "pods refused the change")
    : elideError(stderr || "pods-ctl rejected the command")
}
