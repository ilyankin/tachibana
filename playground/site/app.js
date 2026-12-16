import { element, renderWord } from "./article.js";
import { Tachibana } from "./engine/dist/index.js";

const $ = selector => document.querySelector(selector);
const examples = [
  ["Dinner with friends", "昨日、友達と寿司を食べました。", "食"],
  ["At the library", "📚図書館で本を読みました。", "読"],
  ["Cat at the window", "猫が窓の外を見ました。", "見"],
  ["Summer weather", "今日はとても暑かったです。", "暑"],
  ["Which はし?", "はしを渡る。", "はし"],
  ["Skipping vegetables", "野菜を食べたくなかった。", "食"],
  ["Difficult kanji", "難しい漢字が読めなかった。", "読"],
  ["A letter", "先生に手紙を書きました。", "書"],
];
const picker = $("#examples");
const sentence = $("#sentence");
const form = $("form");
const editor = $("textarea");
const file = $("input");
const source = $("#source");
const error = $("#error");
let db, text, position, generation = 0;

function setSentence(value, offset) {
  text = value;
  sentence.replaceChildren();
  for (const {segment, index} of new Intl.Segmenter("ja").segment(text)) {
    const character = element("span", segment);
    character.dataset.offset = index;
    sentence.append(character);
  }
  sentence.scrollTop = 0;
  lookup(offset);
}

function selectExample() {
  const [, value, focus] = examples[picker.selectedIndex];
  setSentence(value, value.indexOf(focus));
}
examples.forEach(([title], i) => picker.add(new Option(title, i)));
picker.onchange = selectExample;
sentence.onclick = event => {
  if (event.target.dataset.offset) lookup(Number(event.target.dataset.offset));
};
sentence.onkeydown = event => {
  if (!db || $("#import").disabled || !["ArrowLeft", "ArrowRight"].includes(event.key)) return;
  event.preventDefault();
  const current = sentence.querySelector('[data-offset="' + position + '"]');
  if (!current) return;
  const next = event.key === "ArrowRight" ? current.nextElementSibling : current.previousElementSibling;
  if (next) {
    next.scrollIntoView({ block: "nearest" });
    lookup(Number(next.dataset.offset));
  }
};

function edit(active) {
  form.hidden = !active;
  sentence.hidden = active;
  picker.disabled = $("#edit").disabled = $("#import").disabled = active;
  if (active) {
    editor.setCustomValidity("");
    editor.value = text;
    editor.focus();
    editor.select();
  }
}
$("#edit").onclick = () => edit(true);
$("#cancel").onclick = () => edit(false);
editor.oninput = () => editor.setCustomValidity("");
form.onsubmit = event => {
  event.preventDefault();
  if (!editor.value.trim()) {
    editor.setCustomValidity("Enter a sentence first.");
    return editor.reportValidity();
  }
  edit(false);
  if (picker.length === examples.length) {
    const custom = new Option("Custom text");
    custom.disabled = true;
    picker.add(custom);
  }
  picker.selectedIndex = examples.length;
  setSentence(editor.value, 0);
};

const candidates = $("#candidates");

function showCandidate(word, selected) {
  for (const button of candidates.children) {
    button.setAttribute("aria-pressed", String(button === selected));
  }
  const span = word.span;
  for (const ch of sentence.children) {
    const index = Number(ch.dataset.offset);
    ch.classList.toggle("match", index >= span.utf16.start && index < span.utf16.end);
  }
  $("#words").replaceChildren(renderWord(word, db));
  const range = s => s.start + " .. " + s.end;
  const fields = [
    ["Highlighted text", text.slice(span.utf16.start, span.utf16.end)],
    ["Dictionary form", word.term],
    ["UTF-16 units", range(span.utf16)],
    ["UTF-8 bytes", range(span.utf8)],
  ];
  $("#details").replaceChildren(...fields.flatMap(([key, value]) => [element("dt", key), element("dd", value)]));

  const path = $("#path");
  path.replaceChildren();
  // Other hits may follow different paths to the same headword.
  const steps = word.hits[0]?.transformations;
  if (!steps?.length) return;
  path.append(element("h4", "Transformation"), element("div", steps[0].from));
  for (const step of steps) {
    const label = step.inflection.replace(/([a-z])([A-Z])/g, "$1 $2");
    path.append(element("span", label), element("div", step.to));
  }
}

function showMatches(words) {
  if (words.length > 1) {
    for (const word of words) {
      const button = element("button", word.term);
      button.lang = "ja";
      if (word.reading && word.reading !== word.term) button.append(element("small", word.reading));
      button.onclick = () => showCandidate(word, button);
      candidates.append(button);
    }
  }
  showCandidate(words[0], candidates.firstChild);
}

function clearResults() {
  candidates.replaceChildren();
  $("#path").replaceChildren();
  $("#words").replaceChildren();
  $("#details").replaceChildren();
  $("details").hidden = true;
  $("pre").textContent = "";
  for (const ch of sentence.children) ch.className = "";
}

async function lookup(offset) {
  if (!db || $("#import").disabled) return;
  position = offset;
  const request = ++generation;
  error.textContent = "";
  clearResults();
  try {
    const result = await db.lookupWords({ text, position, maxWords: 5 });
    if (request !== generation) return;
    sentence.querySelector('[data-offset="' + offset + '"]').classList.add("selected");
    $("details").hidden = false;
    $("pre").textContent = JSON.stringify(result, (_, v) => typeof v === "bigint" ? String(v) : v, 2);
    if (!result.words.length) {
      $("#words").append(element("p", "No entry here. Try another character or import a larger dictionary."));
      $("#details").append(element("dt", "UTF-16 position"), element("dd", position));
      return;
    }
    showMatches(result.words);
  } catch (e) {
    if (request === generation) error.textContent = "Lookup failed. " + e.message;
  }
}

// Swap workers only after the replacement dictionary has imported successfully.
async function install(zip) {
  const previous = source.textContent;
  const request = ++generation;
  picker.disabled = $("#edit").disabled = $("#import").disabled = true;
  source.textContent = "Opening dictionary…";
  let candidate;
  try {
    candidate = await Tachibana.open({ storage: "memory" });
    if (!zip) {
      const response = await fetch("./sample.zip");
      if (!response.ok) throw new Error("Sample ZIP unavailable.");
      zip = await response.blob();
    }
    const entry = await candidate.install(zip, {
      onProgress: p => {
        if (request === generation && p.total_bytes > 0)
          source.textContent = "Importing… " + Math.floor(Number(p.processed_bytes) / Number(p.total_bytes) * 100) + "%";
      },
    });
    if (!entry.entry_count) throw new Error("Choose a term dictionary with definitions.");
    const old = db;
    db = candidate;
    candidate = null;
    source.textContent = entry.title + " · " + entry.entry_count.toLocaleString("en") + " entries";
    picker.disabled = $("#edit").disabled = $("#import").disabled = false;
    if (old) {
      lookup(position);
      old.close().catch(console.warn);
    } else selectExample();
  } catch (e) {
    source.textContent = db ? previous : "Dictionary unavailable";
    error.textContent = "Could not open the dictionary. " + e.message;
    picker.disabled = $("#edit").disabled = !db;
    $("#import").disabled = false;
    await candidate?.close();
  }
}
$("#import").onclick = () => file.click();
file.onchange = () => {
  const [zip] = file.files;
  file.value = "";
  if (zip) install(zip);
};
install();
