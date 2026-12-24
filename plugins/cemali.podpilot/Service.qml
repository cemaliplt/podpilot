import QtQuick
import Quickshell
import Quickshell.Io
import "Model.js" as Model

Item {
  id: root

  property var settings: ({})

  property bool daemonReachable: false
  property bool daemonCurrent: false
  property bool advertHint: false
  property bool connected: false
  property string deviceName: ""
  property string modelName: ""
  property int modelInt: 0
  property bool isProSeries: false
  property bool isHeadset: false
  property bool supportsNoiseOff: true
  property bool supportsNoiseControl: true
  property bool supportsAdaptive: false
  property bool supportsConversationalAwareness: false
  property bool supportsOneBudANC: false
  property int noiseMode: Model.NOISE_UNKNOWN
  property int adaptiveNoiseLevel: 0
  property bool oneBudANC: false
  property bool conversationalAwareness: false
  property int earDetectionBehavior: Model.EAR_PAUSE_ONE_OUT
  property string mic: ""
  property string micDictation: ""
  property int lidState: Model.LID_UNKNOWN
  property bool schemaUnsupported: false
  property var leftPod: Model.defaultPod()
  property var rightPod: Model.defaultPod()
  property int healthLeft: Model.LEVEL_UNKNOWN
  property int healthRight: Model.LEVEL_UNKNOWN
  property int healthHeadset: Model.LEVEL_UNKNOWN
  property var caseBattery: ({ level: Model.LEVEL_UNKNOWN, charging: false })
  property var headsetBattery: ({ level: Model.LEVEL_UNKNOWN, charging: false })
  property string lastError: ""
  property string actionStatus: ""
  property bool headmouseEnabled: false
  property bool headmouseStarted: false
  property int headmouseSensitivityPercent: 100
  property bool headmousePauseWhenMic: true
  property int headmouseSamples: 0
  property int headmouseClicks: 0
  property int headmouseMovesPx: 0

  readonly property string micCue: hasAirPods ? Model.micCue(mic, micDictation) : ""
  readonly property string healthSummary: hasBattery
    ? Model.healthSummary(isHeadset, healthLeft, healthRight, healthHeadset) : ""
  readonly property bool lowBattery: daemonReachable && Model.anyLow(isHeadset, leftPod, rightPod, headsetBattery)
  readonly property int lowestLevel: daemonReachable
    ? Model.lowestLevel(isHeadset, leftPod, rightPod, headsetBattery) : Model.LEVEL_UNKNOWN
  readonly property string stateHome: Quickshell.env("XDG_STATE_HOME")
    || Quickshell.env("HOME") + "/.local/state"
  readonly property string stateDirectory: stateHome + "/pods"
  readonly property string statePath: stateDirectory + "/status.json"
  readonly property string headmouseConfigPath: stateDirectory + "/headmouse.json"
  readonly property string headmouseStatusPath: stateDirectory + "/headmouse-status.json"
  readonly property string headmouseHelperPath: String(Qt.resolvedUrl("headmouse-config.py")).replace("file://", "")
  readonly property bool hasAirPods: daemonReachable && connected
  // Battery keeps arriving over BLE while the AAP control link is down, so it is not gated on connected.
  readonly property bool hasBattery: daemonReachable
    && (isHeadset
      ? headsetBattery.level !== Model.LEVEL_UNKNOWN
      : (leftPod.level !== Model.LEVEL_UNKNOWN
        || rightPod.level !== Model.LEVEL_UNKNOWN
        || caseBattery.level !== Model.LEVEL_UNKNOWN))

  // How long an optimistic value is held before the daemon's own state wins.
  readonly property int settleHoldMs: 4000
  readonly property int actionStatusMs: 2200

  // One value per control, held over incoming reads until the daemon agrees, so a write
  // already in flight when the click landed cannot snap the control back.
  property var _holds: null

  // A change sent while another is in flight waits its turn, so a change to one control is
  // never lost to another; a newer change to the same control replaces it, as key repeat needs.
  property var _queued: []
  property string _runningField: ""

  readonly property string ctlPath: {
    const value = settings ? settings.ctlPath : undefined
    return typeof value === "string" ? value.trim() : ""
  }

  // A change during a read is kept so the reader runs once more with the newer file.
  property bool _rereadState: false

  function refresh() {
    if (stateReader.running) {
      _rereadState = true
      return
    }
    stateReader.running = true
  }

  function applyLine(raw) {
    var status = Model.parseStatus(raw)
    if (!status.ok) {
      // A line we cannot read still proves the daemon is running and writing.
      daemonReachable = true
      connected = false
      schemaUnsupported = status.schemaTooNew
      lastError = status.lastError
      return
    }
    daemonReachable = true
    schemaUnsupported = false
    lastError = ""
    applyStatus(status)
  }

  // The daemon removes the file when it stops, so an absent file is a stopped daemon.
  function stateGone() {
    daemonReachable = false
    daemonCurrent = false
    advertHint = false
    connected = false
    deviceName = ""
    modelName = ""
    modelInt = 0
    isProSeries = false
    isHeadset = false
    mic = ""
    micDictation = ""
    schemaUnsupported = false
    lastError = ""
  }

  function applyStatus(status) {
    daemonCurrent = status.daemonCurrent
    advertHint = Model.advertHint(status)
    connected = status.connected
    deviceName = status.deviceName
    modelName = status.modelName
    modelInt = status.modelInt
    isProSeries = status.isProSeries
    isHeadset = status.isHeadset
    supportsNoiseOff = status.supportsNoiseOff
    supportsNoiseControl = status.supportsNoiseControl
    supportsAdaptive = status.supportsAdaptive
    supportsConversationalAwareness = status.supportsConversationalAwareness
    supportsOneBudANC = status.supportsOneBudANC
    leftPod = status.left
    rightPod = status.right
    healthLeft = status.healthLeft
    healthRight = status.healthRight
    healthHeadset = status.healthHeadset
    caseBattery = status.caseBattery
    headsetBattery = status.headset
    lidState = status.lidState
    mic = status.mic
    micDictation = status.micDictation

    const settled = Model.settleHolds(status, _holds)
    _holds = settled.holds
    if (_holds === null) settleTimer.stop()
    noiseMode = settled.status.noiseMode
    adaptiveNoiseLevel = settled.status.adaptiveNoiseLevel
    oneBudANC = settled.status.oneBudANC
    conversationalAwareness = settled.status.conversationalAwareness
    earDetectionBehavior = settled.status.earDetectionBehavior
  }

  function _send(change, field, optimistic) {
    if (change === null) return
    const entry = { change: change, field: field, value: optimistic }
    if (commandProcess.running) {
      _holds = Model.holdChange(_holds, field, optimistic)
      root[field] = optimistic
      _queued = Model.queueChange(_queued, entry)
      settleTimer.restart()
      return
    }
    _run(entry)
  }

  // A read or the settle timer can let go of a waiting change's hold, so each command holds again as it goes out.
  function _run(entry) {
    _holds = Model.holdChange(_holds, entry.field, entry.value)
    root[entry.field] = entry.value
    _runningField = entry.field
    settleTimer.restart()
    commandProcess.command = Model.commandFor(daemonCurrent, ctlPath, entry.change)
    commandProcess.running = true
  }

  // Guards the keyboard and the bar's right click too, not just the panel rows.
  function setNoiseMode(mode) {
    if (availableModes().indexOf(mode) < 0) return
    _send(Model.noiseChange(mode), "noiseMode", mode)
  }

  function availableModes() {
    return Model.availableModes(supportsNoiseControl, supportsNoiseOff, supportsAdaptive)
  }

  function cycleNoiseMode() {
    if (!hasAirPods) return
    var modes = availableModes()
    if (modes.length === 0) return
    var at = modes.indexOf(noiseMode)
    // An unknown current mode has no next one, so start at the head instead of past it.
    setNoiseMode(at < 0 ? modes[0] : modes[(at + 1) % modes.length])
  }

  function setAdaptiveNoiseLevel(level) {
    var clamped = Math.max(0, Math.min(100, Math.round(level)))
    _send(Model.adaptiveChange(clamped), "adaptiveNoiseLevel", clamped)
  }

  function setConversationalAwareness(enabled) {
    _send(Model.switchChange("conversational_awareness", enabled), "conversationalAwareness", enabled)
  }

  function setOneBudANC(enabled) {
    _send(Model.switchChange("one_bud_anc", enabled), "oneBudANC", enabled)
  }

  function setEarDetectionBehavior(behavior) {
    _send(Model.earChange(behavior), "earDetectionBehavior", behavior)
  }

  // A headset offers two choices, so its cycle skips the both-out setting.
  function cycleEarDetection() {
    setEarDetectionBehavior(Model.nextEarBehavior(earDetectionBehavior, isHeadset))
  }

  Timer {
    // Bounds the optimistic hold, and re-reads because a command that changed nothing
    // leaves the daemon's file untouched, so no watch fires to correct the display.
    id: settleTimer
    interval: root.settleHoldMs
    repeat: false
    onTriggered: { root._holds = null; root.refresh() }
  }

  Timer {
    id: actionStatusTimer
    interval: root.actionStatusMs
    repeat: false
    onTriggered: root.actionStatus = ""
  }

  // Only watches: FileView buffers the whole file with no size cap, so the reader below does the reading.
  FileView {
    id: stateWatch
    path: root.statePath
    watchChanges: true
    preload: false
    printErrors: false
    onFileChanged: root.refresh()
  }

  function rearmStateWatch() {
    stateWatch.watchChanges = false
    stateWatch.watchChanges = true
    refresh()
  }

  // FileView watches one parent level, so a new pods directory can arm the file watch.
  FileView {
    id: stateDirectoryWatch
    path: root.stateDirectory
    watchChanges: !root.daemonReachable
    preload: false
    printErrors: false
    onFileChanged: root.rearmStateWatch()
  }

  // On a fresh state home, re-arm both watches before reading any file already published there.
  FileView {
    path: root.stateHome
    watchChanges: !root.daemonReachable
    preload: false
    printErrors: false
    onFileChanged: {
      stateDirectoryWatch.watchChanges = false
      stateDirectoryWatch.watchChanges = Qt.binding(() => !root.daemonReachable)
      root.rearmStateWatch()
    }
  }

  Process {
    id: stateReader
    running: false
    command: ["head", "-c", String(Model.MAX_STATUS_BYTES + 1), "--", root.statePath]
    stdout: StdioCollector { id: stateOut; waitForEnd: true }
    onExited: function (exitCode) {
      if (exitCode !== 0) root.stateGone()
      else root.applyLine(stateOut.text)
      if (root._rereadState) {
        root._rereadState = false
        root.refresh()
      }
    }
  }

  property bool _rereadHeadmouse: false

  function refreshHeadmouse() {
    if (headmouseConfigReader.running || headmouseStatusReader.running) {
      _rereadHeadmouse = true
      return
    }
    headmouseConfigReader.running = true
    headmouseStatusReader.running = true
  }

  function applyHeadmouseConfig(raw, ok) {
    const parsed = ok ? Model.parseHeadmouseConfig(raw) : { ok: false, enabled: false, sensitivityPercent: 100, pauseWhenMic: true }
    if (parsed.ok) {
      headmouseEnabled = parsed.enabled
      headmouseSensitivityPercent = parsed.sensitivityPercent
      headmousePauseWhenMic = parsed.pauseWhenMic !== false
    } else {
      headmouseEnabled = false
      headmouseSensitivityPercent = 100
      headmousePauseWhenMic = true
    }
  }

  function applyHeadmouseStatus(raw, ok) {
    const parsed = ok ? Model.parseHeadmouseStatus(raw) : { ok: false, started: false, samples: 0, clicks: 0, movesPx: 0 }
    headmouseStarted = parsed.ok && parsed.started
    headmouseSamples = parsed.ok ? parsed.samples : 0
    headmouseClicks = parsed.ok ? parsed.clicks : 0
    headmouseMovesPx = parsed.ok ? parsed.movesPx : 0
  }

  function writeHeadmouseConfig() {
    if (headmouseWriter.running) {
      _rereadHeadmouse = true
      return
    }
    headmouseWriter.command = ["python3", headmouseHelperPath, headmouseConfigPath,
      headmouseEnabled ? "1" : "0", (headmouseSensitivityPercent / 100).toFixed(2),
      headmousePauseWhenMic ? "1" : "0"]
    headmouseWriter.running = true
  }

  function setHeadmouseEnabled(enabled) {
    if (!hasAirPods) return
    headmouseEnabled = enabled
    writeHeadmouseConfig()
  }

  function setHeadmouseSensitivityPercent(percent) {
    if (!hasAirPods) return
    headmouseSensitivityPercent = percent
    writeHeadmouseConfig()
  }

  function setHeadmousePauseWhenMic(pause) {
    if (!hasAirPods) return
    headmousePauseWhenMic = pause
    writeHeadmouseConfig()
  }

  FileView {
    path: root.headmouseConfigPath
    watchChanges: true
    preload: false
    printErrors: false
    onFileChanged: root.refreshHeadmouse()
  }

  FileView {
    path: root.headmouseStatusPath
    watchChanges: true
    preload: false
    printErrors: false
    onFileChanged: root.refreshHeadmouse()
  }

  Process {
    id: headmouseConfigReader
    running: false
    command: ["head", "-c", "4097", "--", root.headmouseConfigPath]
    stdout: StdioCollector { id: headmouseConfigOut; waitForEnd: true }
    onExited: function (exitCode) {
      root.applyHeadmouseConfig(headmouseConfigOut.text, exitCode === 0)
      if (root._rereadHeadmouse && !headmouseStatusReader.running) {
        root._rereadHeadmouse = false
        root.refreshHeadmouse()
      }
    }
  }

  Process {
    id: headmouseStatusReader
    running: false
    command: ["head", "-c", "4097", "--", root.headmouseStatusPath]
    stdout: StdioCollector { id: headmouseStatusOut; waitForEnd: true }
    onExited: function (exitCode) {
      root.applyHeadmouseStatus(headmouseStatusOut.text, exitCode === 0)
      if (root._rereadHeadmouse && !headmouseConfigReader.running) {
        root._rereadHeadmouse = false
        root.refreshHeadmouse()
      }
    }
  }

  Process {
    id: headmouseWriter
    running: false
    command: []
    onExited: function (exitCode) {
      if (exitCode === 0) {
        root.refreshHeadmouse()
      } else if (root._rereadHeadmouse) {
        root._rereadHeadmouse = false
        root.refreshHeadmouse()
      }
    }
  }

  Component.onCompleted: { refresh(); refreshHeadmouse() }

  Process {
    id: commandProcess
    running: false
    command: []
    stderr: StdioCollector { id: commandErr; waitForEnd: true }
    onExited: function (exitCode) {
      if (exitCode !== 0) {
        // Only the refused control lets go; the re-read here shows the daemon's value for it.
        root._holds = Model.releaseHold(root._holds, root._runningField, root._queued)
        root.refresh()
        // Clear first so an identical refusal still fires onActionStatusChanged for the bar tooltip.
        root.actionStatus = ""
        // The program that ran picks the fallback because daemonCurrent can change during the read.
        root.actionStatus = Model.commandFailureText(
          exitCode, commandProcess.command[0] === Model.SET_PROGRAM, commandErr.text)
        actionStatusTimer.restart()
      }
      if (root._queued.length > 0) {
        const next = root._queued[0]
        root._queued = root._queued.slice(1)
        root._run(next)
      }
    }
  }
}
