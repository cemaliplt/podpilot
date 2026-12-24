// Run with: deno test --allow-read --import-map=tests/gnome_import_map.json tests/ui_labels.test.js
import * as Gnome from '../packaging/gnome-extension/pods@superwhisper.com/shared.js';

const root = new URL('../', import.meta.url);
const read = path => Deno.readTextFileSync(new URL(path, root));

// Sample input: "| `mode.anc` | Noise Cancellation | yes | yes | yes | yes |".
function contract() {
    const rows = new Map();
    for (const line of read('docs/ui-labels.md').split('\n')) {
        const cells = line.split('|').map(cell => cell.trim());
        if (cells.length !== 8 || !cells[1].startsWith('`'))
            continue;
        const [, key, label, omarchy, gnome, plasma, tray] = cells;
        rows.set(key.replaceAll('`', ''), {label, omarchy, gnome, plasma, tray});
    }
    return rows;
}

function omarchyLabels() {
    const M = new Function(`${read('Model.js')}; return {noiseModeName, earChoices, podMeta, lidText, ` +
        'LABEL_BATTERY, LABEL_BATTERY_HEALTH, LABEL_LISTENING_MODE, LABEL_ADAPTIVE_NOISE, LABEL_EAR_DETECTION, ' +
        'LABEL_CONVERSATION_AWARENESS, CAPTION_CONVERSATION_AWARENESS, LABEL_ONE_BUD_ANC, CAPTION_ONE_BUD_ANC, ' +
        'LABEL_LEFT, LABEL_RIGHT, LABEL_CASE, LABEL_HEADPHONES, NOT_CONNECTED_TEXT, DAEMON_DOWN_TEXT, ' +
        'DAEMON_DOWN_GUIDANCE, NOISE_OFF, NOISE_TRANSPARENCY, NOISE_ADAPTIVE, NOISE_ANC, LID_OPEN, LID_CLOSED}')();
    const [one, both, off] = M.earChoices(false).map(choice => choice.label);
    const [pause, headsetOff] = M.earChoices(true).map(choice => choice.label);
    return {
        'mode.off': M.noiseModeName(M.NOISE_OFF),
        'mode.transparency': M.noiseModeName(M.NOISE_TRANSPARENCY),
        'mode.adaptive': M.noiseModeName(M.NOISE_ADAPTIVE),
        'mode.anc': M.noiseModeName(M.NOISE_ANC),
        'section.battery': M.LABEL_BATTERY,
        'battery.health': M.LABEL_BATTERY_HEALTH,
        'section.mode': M.LABEL_LISTENING_MODE,
        'adaptive.title': M.LABEL_ADAPTIVE_NOISE,
        'switch.ca': M.LABEL_CONVERSATION_AWARENESS,
        'switch.ca.caption': M.CAPTION_CONVERSATION_AWARENESS,
        'switch.onebud': M.LABEL_ONE_BUD_ANC,
        'switch.onebud.caption': M.CAPTION_ONE_BUD_ANC,
        'ear.title': M.LABEL_EAR_DETECTION,
        'ear.buds.one': one,
        'ear.buds.both': both,
        'ear.buds.off': off,
        'ear.headset.pause': pause,
        'ear.headset.off': headsetOff,
        'battery.left': M.LABEL_LEFT,
        'battery.right': M.LABEL_RIGHT,
        'battery.case': M.LABEL_CASE,
        'battery.headphones': M.LABEL_HEADPHONES,
        'meta.in-ear': M.podMeta({charging: false, inEar: true}),
        'meta.charging': M.podMeta({charging: true, inEar: true}),
        'meta.open': M.lidText(M.LID_OPEN),
        'meta.closed': M.lidText(M.LID_CLOSED),
        'status.not-connected': M.NOT_CONNECTED_TEXT,
        'status.daemon-down': M.DAEMON_DOWN_TEXT,
        'status.guidance': M.DAEMON_DOWN_GUIDANCE,
    };
}

function gnomeLabels() {
    const mode = value => Gnome.MODES.find(entry => entry[3] === value)[0];
    const battery = key => Gnome.BATTERIES.find(entry => entry[0] === key)[1];
    const [ca, onebud] = Gnome.SWITCHES;
    return {
        'mode.off': mode(0),
        'mode.transparency': mode(2),
        'mode.adaptive': mode(3),
        'mode.anc': mode(1),
        'section.battery': Gnome.BATTERY_TITLE,
        'section.mode': Gnome.MODE_TITLE,
        'adaptive.title': Gnome.ADAPTIVE_TITLE,
        'switch.ca': ca[0],
        'switch.ca.caption': ca[1],
        'switch.onebud': onebud[0],
        'switch.onebud.caption': onebud[1],
        'ear.title': Gnome.EAR_TITLE,
        'ear.buds.one': Gnome.EAR_MODES[0][0],
        'ear.buds.both': Gnome.EAR_MODES[1][0],
        'ear.buds.off': Gnome.EAR_MODES[2][0],
        'ear.headset.pause': Gnome.HEADSET_EAR_MODES[0][0],
        'ear.headset.off': Gnome.HEADSET_EAR_MODES[1][0],
        'battery.left': battery('left'),
        'battery.right': battery('right'),
        'battery.case': battery('case'),
        'battery.headphones': battery('headset'),
        'meta.in-ear': Gnome.podMeta('left', {charging: false, in_ear: true}),
        'meta.charging': Gnome.podMeta('left', {charging: true, in_ear: true}),
        'meta.open': Gnome.LID_LABELS[0],
        'meta.closed': Gnome.LID_LABELS[1],
        'status.connected': Gnome.CONNECTED_TEXT,
        'status.not-connected': Gnome.NOT_CONNECTED_TEXT,
        'status.not-changed': Gnome.NOT_CHANGED_TEXT,
        'status.daemon-down': Gnome.DAEMON_DOWN_TEXT,
        'status.guidance': Gnome.DAEMON_DOWN_GUIDANCE,
    };
}

// Reads one quoted literal out of labels.rs, failing loudly when the shape it expects is gone.
function rustLiteral(source, pattern, key) {
    const match = source.match(pattern);
    if (!match)
        throw new Error(`labels.rs no longer matches ${pattern} for ${key}`);
    return match[1];
}

const RUST_EAR_BEHAVIOR = {
    PauseWhenOneRemoved: 0,
    PauseWhenBothRemoved: 1,
    Disabled: 2,
};
const WORD_EAR_BEHAVIOR = {one: 0, both: 1, off: 2};

// Sample input: `label: "Never pause", sets: EarDetectionBehavior::Disabled, also: None,` inside `const BUD_EAR_CHOICES:`.
function rustEarChoices(source, name) {
    const block = source.split(`const ${name}:`)[1]?.split('];')[0];
    if (!block)
        throw new Error(`labels.rs has no ${name}`);
    const matches = [...block.matchAll(
        /label:\s*"([^"]+)",\s*sets:\s*EarDetectionBehavior::(\w+),\s*also:\s*(None|Some\(EarDetectionBehavior::(\w+)\)),/g,
    )];
    if (matches.length === 0)
        throw new Error(`labels.rs ${name} no longer matches EarChoice shape`);
    return matches.map(([, label, sets, , also]) => {
        const setVal = RUST_EAR_BEHAVIOR[sets];
        const covers = also ? [setVal, RUST_EAR_BEHAVIOR[also]] : [setVal];
        return {label, sets: setVal, covers};
    });
}

function trayLabels() {
    const rs = read('crates/daemon/src/daemon/tray/labels.rs');
    const constant = name => rustLiteral(rs, new RegExp(`const ${name}: &str = "([^"]+)";`), name);
    const arm = variant => rustLiteral(rs, new RegExp(`NoiseMode::${variant} => "([^"]+)"`), variant);
    const part = variant => rustLiteral(rs, new RegExp(`\\(Part::${variant}, "([^"]+)"`), variant);
    const [one, both, off] = rustEarChoices(rs, 'BUD_EAR_CHOICES').map(choice => choice.label);
    const [pause, headsetOff] = rustEarChoices(rs, 'HEADSET_EAR_CHOICES').map(choice => choice.label);
    return {
        'mode.off': arm('Off'),
        'mode.transparency': arm('Transparency'),
        'mode.adaptive': arm('Adaptive'),
        'mode.anc': arm('Anc'),
        'adaptive.title': constant('ADAPTIVE_NOISE'),
        'switch.ca': constant('CONVERSATION_AWARENESS'),
        'switch.onebud': constant('ONE_BUD_ANC'),
        'ear.title': constant('EAR_DETECTION'),
        'ear.buds.one': one,
        'ear.buds.both': both,
        'ear.buds.off': off,
        'ear.headset.pause': pause,
        'ear.headset.off': headsetOff,
        'battery.left': part('Left'),
        'battery.right': part('Right'),
        'battery.case': part('Case'),
        'battery.headphones': part('Headphones'),
        'meta.in-ear': rustLiteral(rs, /in_ear\(state, side\)\.then_some\("([^"]+)"\)/, 'meta.in-ear'),
        'meta.charging': rustLiteral(rs, /charge\.charging\.then_some\("([^"]+)"\)/, 'meta.charging'),
        'meta.open': rustLiteral(rs, /LidState::Open => Some\("([^"]+)"\)/, 'meta.open'),
        'meta.closed': rustLiteral(rs, /LidState::Closed => Some\("([^"]+)"\)/, 'meta.closed'),
        'status.not-connected': constant('NOT_CONNECTED'),
    };
}

function plasmaLabels() {
    const M = new Function(`${read('Model.js')}; return {noiseModeName, earChoices, podMeta, lidText, ` +
        'LABEL_BATTERY, LABEL_BATTERY_HEALTH, LABEL_LISTENING_MODE, LABEL_ADAPTIVE_NOISE, LABEL_EAR_DETECTION, ' +
        'LABEL_CONVERSATION_AWARENESS, CAPTION_CONVERSATION_AWARENESS, LABEL_ONE_BUD_ANC, CAPTION_ONE_BUD_ANC, ' +
        'LABEL_LEFT, LABEL_RIGHT, LABEL_CASE, LABEL_HEADPHONES, CONNECTED_TEXT, NOT_CONNECTED_TEXT, ' +
        'DAEMON_DOWN_TEXT, DAEMON_DOWN_GUIDANCE, NOISE_OFF, NOISE_TRANSPARENCY, NOISE_ADAPTIVE, NOISE_ANC, ' +
        'LID_OPEN, LID_CLOSED}')();
    const P = new Function(`${read('packaging/plasma-widget/com.superwhisper.pods/contents/ui/PodsModel.js')}; ` +
        'return {caseMeta}')();
    const [one, both, off] = M.earChoices(false).map(choice => choice.label);
    const [pause, headsetOff] = M.earChoices(true).map(choice => choice.label);
    return {
        'mode.off': M.noiseModeName(M.NOISE_OFF),
        'mode.transparency': M.noiseModeName(M.NOISE_TRANSPARENCY),
        'mode.adaptive': M.noiseModeName(M.NOISE_ADAPTIVE),
        'mode.anc': M.noiseModeName(M.NOISE_ANC),
        'section.battery': M.LABEL_BATTERY,
        'section.mode': M.LABEL_LISTENING_MODE,
        'adaptive.title': M.LABEL_ADAPTIVE_NOISE,
        'switch.ca': M.LABEL_CONVERSATION_AWARENESS,
        'switch.ca.caption': M.CAPTION_CONVERSATION_AWARENESS,
        'switch.onebud': M.LABEL_ONE_BUD_ANC,
        'switch.onebud.caption': M.CAPTION_ONE_BUD_ANC,
        'ear.title': M.LABEL_EAR_DETECTION,
        'ear.buds.one': one,
        'ear.buds.both': both,
        'ear.buds.off': off,
        'ear.headset.pause': pause,
        'ear.headset.off': headsetOff,
        'battery.left': M.LABEL_LEFT,
        'battery.right': M.LABEL_RIGHT,
        'battery.case': M.LABEL_CASE,
        'battery.headphones': M.LABEL_HEADPHONES,
        'meta.in-ear': M.podMeta({charging: false, inEar: true}),
        'meta.charging': M.podMeta({charging: true, inEar: true}),
        'meta.open': P.caseMeta(M, {lidState: M.LID_OPEN, caseBattery: {charging: false}}),
        'meta.closed': P.caseMeta(M, {lidState: M.LID_CLOSED, caseBattery: {charging: false}}),
        'status.connected': M.CONNECTED_TEXT,
        'status.not-connected': M.NOT_CONNECTED_TEXT,
        'status.daemon-down': M.DAEMON_DOWN_TEXT,
        'status.guidance': M.DAEMON_DOWN_GUIDANCE,
    };
}

Deno.test('every surface shows the labels docs/ui-labels.md lists, in its casing', () => {
    const rows = contract();
    if (rows.size < 25)
        throw new Error(`docs/ui-labels.md table read only ${rows.size} rows`);
    const surfaces = {omarchy: omarchyLabels(), gnome: gnomeLabels(), plasma: plasmaLabels(), tray: trayLabels()};
    const failures = [];
    for (const [surface, labels] of Object.entries(surfaces)) {
        for (const key of Object.keys(labels)) {
            if (!rows.has(key))
                failures.push(`${surface} shows ${key}, which the contract does not list`);
        }
        for (const [key, row] of rows) {
            const flag = row[surface];
            const actual = labels[key];
            if (flag === 'no') {
                if (actual !== undefined)
                    failures.push(`${surface} shows ${key} but the contract says no`);
                continue;
            }
            const expected = flag === 'lower' ? row.label.toLowerCase() : row.label;
            if (flag !== 'yes' && flag !== 'lower')
                failures.push(`${key} has an unknown ${surface} flag ${flag}`);
            else if (actual !== expected)
                failures.push(`${surface} ${key}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
        }
    }
    if (failures.length > 0)
        throw new Error(failures.join('\n'));
});

// Multi-word labels only, so a word like Off or Case in ordinary code cannot trip the check.
Deno.test('each surface spells the shared labels in its one source file only', () => {
    const phrases = [...contract().values()].map(row => row.label).filter(label => /[ -]/.test(label));
    const others = [
        ...['Panel.qml', 'Service.qml', 'ModeRow.qml', 'ValueRow.qml', 'PodRow.qml', 'SliderRow.qml', 'ToggleRow.qml'],
        'packaging/gnome-extension/pods@superwhisper.com/extension.js',
        'packaging/gnome-extension/pods@superwhisper.com/quickSettings.js',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/main.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/CompactRepresentation.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/FullRepresentation.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/BatteryRow.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/ToggleRow.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/ConfigGeneral.qml',
        'packaging/plasma-widget/com.superwhisper.pods/contents/ui/PodsModel.js',
        'crates/daemon/src/daemon/tray/menu.rs',
        'crates/daemon/src/daemon/tray/item.rs',
    ];
    const copies = [];
    for (const path of others) {
        // A Rust test module spells expected rows on purpose, so only the code above it counts.
        const source = read(path).split('#[cfg(test)]')[0];
        for (const phrase of phrases) {
            if (source.includes(`"${phrase}"`) || source.includes(`'${phrase}'`))
                copies.push(`${path} spells "${phrase}"`);
        }
    }
    if (copies.length > 0)
        throw new Error(copies.join('\n'));
});

Deno.test('every surface maps each ear choice to the same behavior it sets and covers', () => {
    const M = new Function(`${read('Model.js')}; return {earChoices}`)();
    const rs = read('crates/daemon/src/daemon/tray/labels.rs');
    const gnome = choices => choices.map(([label, word, covers]) => ({
        label,
        sets: WORD_EAR_BEHAVIOR[word],
        covers,
    }));
    const pairs = [
        ['buds', M.earChoices(false), gnome(Gnome.EAR_MODES), rustEarChoices(rs, 'BUD_EAR_CHOICES')],
        ['headset', M.earChoices(true), gnome(Gnome.HEADSET_EAR_MODES), rustEarChoices(rs, 'HEADSET_EAR_CHOICES')],
    ];
    for (const [kind, omarchy, gnomeChoices, tray] of pairs) {
        const expected = JSON.stringify(omarchy);
        if (JSON.stringify(gnomeChoices) !== expected)
            throw new Error(`GNOME ${kind} ear choices diverge from Model.js`);
        if (JSON.stringify(tray) !== expected)
            throw new Error(`Tray ${kind} ear choices diverge from Model.js`);
    }
});
