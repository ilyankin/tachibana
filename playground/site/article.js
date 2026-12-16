// Dictionary markup is data. Never copy its HTML, styles, URLs or event attributes.
const tags = new Set([
  "div", "span", "p", "br", "ruby", "rt", "rp", "b", "i", "strong", "em", "small",
  "sub", "sup", "ul", "ol", "li", "table", "thead", "tbody", "tfoot", "tr", "th", "td",
]);

export function element(tag, content) {
  const node = document.createElement(tag);
  if (content != null) node.textContent = content;
  return node;
}

async function image(parent, item, load) {
  const placeholder = element("span", item.description || item.title || "Image unavailable");
  parent.append(placeholder);
  try {
    const bytes = await load(item.path);
    if (!bytes || !placeholder.isConnected) return;
    const img = element("img");
    img.alt = item.description || item.title || "";
    const url = URL.createObjectURL(new Blob([bytes]));
    try {
      img.src = url;
      await img.decode();
      placeholder.replaceWith(img);
    } finally {
      URL.revokeObjectURL(url);
    }
  } catch {
    // A missing or unreadable resource should leave the rest of the entry usable.
  }
}

function structured(parent, value, load) {
  if (typeof value === "string") return parent.append(value);
  if (Array.isArray(value)) {
    for (const child of value) structured(parent, child, load);
    return;
  }
  if (!value || typeof value !== "object") return;
  if (value.tag === "img") return image(parent, value, load);
  const kind = value.data?.content;
  const node = element(tags.has(value.tag) ? value.tag : "span");
  if (value.style?.fontWeight === "bold") node.style.fontWeight = "bold";
  if (value.style?.fontStyle === "italic") node.style.fontStyle = "italic";
  if (typeof value.lang === "string") node.lang = value.lang;
  if (typeof value.title === "string") node.title = value.title;
  if (typeof kind === "string") node.dataset.kind = kind;
  if (value.data?.class === "tag") node.className = "tag";
  if (kind === "example-sentence") node.append(element("h4", "Example"));
  if (kind === "part-of-speech-info" && value.title) node.textContent = value.title;
  else structured(node, value.content, load);
  parent.append(node);
}

function renderGloss(parent, item, load) {
  if (item.type === "Text") parent.append(item.text);
  if (item.type === "FormOf") parent.append("Form of " + item.term);
  if (item.type === "Image") image(parent, item, load);
  if (item.type === "StructuredContent") structured(parent, JSON.parse(item.raw_json), load);
}

function definitions(article, section, db) {
  const body = element("div");
  body.className = "definition";
  const labels = new Set([...article.definition_tags, ...article.term_tags]);
  for (const code of labels) {
    const tag = section.tags.find(t => t.name === code);
    const badge = element("span", tag?.category === "partOfSpeech" && tag.notes ? tag.notes : code);
    badge.className = "tag";
    if (tag?.notes) badge.title = tag.notes;
    body.append(badge);
  }

  const list = element("ol");
  const load = path => db.loadResource(section.snapshot_id, path);
  for (const item of article.glossary) {
    const part = element("li");
    renderGloss(part, item, load);
    if (part.hasChildNodes()) list.append(part);
  }
  if (list.childElementCount) {
    body.append(element("h4", "Definitions"));
    // Structured dictionaries can supply their own sense groups and numbering.
    if (list.childElementCount === 1 && list.querySelector("ol, ul")) {
      body.append(...list.firstChild.childNodes);
    } else body.append(list);
  }
  return body;
}

export function renderWord(word, db) {
  const entry = element("article");
  const heading = element("h3", word.term);
  heading.lang = "ja";
  if (word.reading && word.reading !== word.term) heading.append(element("small", word.reading));
  entry.append(heading);
  for (const section of word.sections) {
    for (const article of section.articles) entry.append(definitions(article, section, db));
    const source = element("p", section.title);
    source.className = "attribution";
    entry.append(source);
  }
  return entry;
}
