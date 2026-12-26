// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// The generated parts of docs/accuracy.md, and the chart in it. scripts/accuracy.mjs writes them.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { totalsOfDocuments } from './accuracy-documents.mjs';
import { totalsOfJudged } from './accuracy-judged.mjs';
import { OUTCOMES, namedMistakes, pagesOfLine, totalsOfPages, whenDrawn } from './accuracy-pages.mjs';
import { currentReasons } from './accuracy-reasons.mjs';

const docs = fileURLToPath(new URL('../docs', import.meta.url));
const REPOSITORY = 'https://github.com/nullptrerror/pave-core';
const VERAPDF = fileURLToPath(new URL('../accuracy/verapdf.json', import.meta.url));
const TECHNIQUES = fileURLToPath(new URL('../accuracy/techniques.json', import.meta.url));
const LABELS = { verapdf: 'veraPDF', techniques: 'Techniques', pages: 'Real pages' };

const percent = (part, all) => `${((100 * part) / all).toFixed(1)} %`;
const idOfTechnique = (path) => /UA1_Tpdf-([A-Z]\d?_F\d+)\.pdf$/.exec(path)?.[1];
const day = (time) => time.slice(0, 10);

function table(columns, rows) {
  const line = (cells) => `| ${cells.join(' | ')} |`;
  return [line(columns), line(columns.map(() => '---')), ...rows.map(line)].join('\n');
}

/** Replaces what is between the two comments with this name. */
export function replacePart(page, name, content) {
  const [start, end] = [`<!-- BEGIN ${name} -->`, `<!-- END ${name} -->`];
  const [from, to] = [page.indexOf(start), page.indexOf(end)];
  if (from < 0 || to < from) throw new Error(`docs/accuracy.md has no part "${name}"`);
  return `${page.slice(0, from)}${start}\n\n${content}\n\n${page.slice(to)}`;
}

function resultsTable(sets, last) {
  const rows = Object.entries(sets).map(([set, { name, wrong, right }]) => {
    const { found, byFailure, other, missed, clean } = last[set];
    return [name, `**${found} of ${wrong}** (${percent(found, wrong)})`, byFailure, other, missed, `**${clean} of ${right}** (${percent(clean, right)})`];
  });
  return table(['Set', 'Wrong files found', 'By a failure', 'Only another finding', 'Nothing found', 'Right files that pass'], rows);
}

/** The same count for another program. */
function comparison(sets, results, other) {
  const rows = Object.entries(sets).flatMap(([set, { wrong, right }]) => {
    const { totals, commit } = other[set];
    if (commit !== results[set].commit) throw new Error('accuracy/verapdf.json is about other files. Run scripts/accuracy-verapdf.mjs.');
    const row = (what, key, all) => [`${LABELS[set]}: ${what}`, `${results[set].totals[key]} of ${all}`, `${totals[key]} of ${all}`];
    return [
      row('wrong files that fail for their mistake', 'byFailure', wrong),
      row('the same with warnings and advice', 'found', wrong),
      row('right files that pass', 'clean', right),
    ];
  });
  return table(['Files', 'PAVE', `veraPDF ${other.version}`], rows);
}

const linkTo = (source, commit, path) => `[${path.split('/').at(-1)}](${addressOf(source, commit, path)})`;
const NOBODY = 'Nobody has looked at it yet.';

/** Test files that PAVE should judge in another way: those to solve, and those nobody has looked at. */
export function openFiles(sets, results, { known, unknown }, expected) {
  const outcomes = { other: 'Only another finding', missed: 'Nothing found', alarm: 'Right, but fails' };
  const open = [
    ...unknown.map((place) => [place, { why: NOBODY }]),
    ...known.filter((reason) => reason.open).flatMap((reason) => reason.places.map((place) => [place, reason])),
  ];
  const parts = Object.entries(sets).map(([set, { name, source }]) => {
    const own = open.filter(([[of]]) => of === set).sort(([[, a]], [[, b]]) => a.localeCompare(b, 'en', { numeric: true }));
    if (!own.length) return `**${name}:** none.`;
    const rows = own.map(([[, path, [outcome, ...ids]], { why, issue }]) => {
      const mistake = expected[idOfTechnique(path)]?.wrong ?? [outcomes[outcome], ...ids.map((id) => `\`${id}\``)].join(', ');
      return [linkTo(source, results[set].commit, path), mistake, why, issue ? `[#${issue}](${REPOSITORY}/issues/${issue})` : ''];
    });
    return `**${name}:** ${own.length}\n\n${table(['File', 'What is wrong', 'Why PAVE does not know it', 'Help wanted'], rows)}`;
  });
  return parts.join('\n\n');
}

/** Test files whose result stays, although it counts as a mistake. */
export function keptFiles(sets, results, { known }) {
  const rows = known.filter((reason) => !reason.open).map(({ places, why }) => {
    return [places.length, places.map(([set, path]) => linkTo(sets[set].source, results[set].commit, path)).join(', '), why];
  });
  return table(['Count', 'Files', 'Why'], rows);
}

const RIGHT = { pave: 'PAVE', verapdf: 'veraPDF', both: 'Depends on how the text is read' };

/** Why the two programs differ, and who is right. */
export function differencesTable({ known, unknown }) {
  const all = known.reduce((sum, { places }) => sum + places.length, unknown.length);
  const rows = [...known, ...unknown.map((place) => ({ ...place, why: NOBODY, places: [place] }))]
    .sort((a, b) => a.clause.localeCompare(b.clause, 'en', { numeric: true }))
    .map(({ clause, only, places, why, right }) => {
      const [{ source, commit, path }] = places;
      return [clause, RIGHT[only], `${places.length} ([example](${addressOf(source, commit, path)}))`, why, RIGHT[right] ?? ''];
    });
  const count = `These are all ${all} differences. ${unknown.length ? `Nobody has looked at ${unknown.length} of them yet.` : 'We have looked at each one.'}`;
  return `${count}\n\n${table(['Clause', 'Only in', 'Documents', 'Why', 'Who is right, in our view'], rows)}`;
}

/** The address of a file at the version that was measured. */
const addressOf = (source, commit, path) => `${source}/blob/${commit}/${path.split('/').map(encodeURIComponent).join('/')}`;

function documentsTable({ veraPDF, sources }) {
  const { files, unread, same, both, verapdf, pave } = totalsOfDocuments(sources);
  const rows = [
    ['Clauses that fail in both', both],
    [`Clauses that only fail in veraPDF ${veraPDF}`, verapdf],
    ['Clauses that only fail in PAVE', pave],
    ['Documents without a difference', `${same} of ${files}`],
    ['Documents that veraPDF cannot read, so nothing is compared', unread],
  ];
  return table(['Real documents', 'Count'], rows);
}

/** For each clause, how many documents fail it in which program, with an example for a difference. */
export function clausesTable({ sources }) {
  const clauses = new Map();
  for (const { source, commit, files } of sources) {
    for (const [path, file] of Object.entries(files)) {
      for (const part of ['both', 'verapdf', 'pave']) {
        for (const entry of file[part]) {
          const clause = entry.split(' ')[0];
          const row = clauses.get(clause) ?? { both: [], verapdf: [], pave: [] };
          clauses.set(clause, row);
          row[part].push(addressOf(source, commit, path));
        }
      }
    }
  }
  const cell = (addresses) => (addresses.length ? `${addresses.length} ([example](${addresses[0]}))` : '0');
  const rows = [...clauses].sort(([a], [b]) => a.localeCompare(b, 'en', { numeric: true }));
  return table(['Clause', 'Both', 'Only veraPDF', 'Only PAVE'], rows.map(([clause, row]) => [clause, row.both.length, cell(row.verapdf), cell(row.pave)]));
}

/** For each kind of finding that only PAVE has, how many of the judged places are right. */
export function judgedTable(kinds) {
  const { right, wrong, unclear, lost, solved, open, checked } = totalsOfJudged(kinds);
  const sentences = [
    `**${right} of ${right + wrong} judged places are right (${percent(right, right + wrong)}).**`,
    `Unclear: ${unclear}. Not judged yet: ${open}. No longer reported: ${solved} wrong and ${lost} right ones. Checked by a person: ${checked}.`,
  ];
  const rows = kinds.map(({ id, documents, places, ...parts }) => {
    const counts = ['right', 'wrong', 'unclear', 'solved', 'lost', 'open'].map((part) => parts[part].length);
    return [`\`${id}\``, documents, places, ...counts];
  });
  const columns = ['Finding', 'Documents', 'Places', 'Right', 'Wrong', 'Unclear', 'Wrong, solved', 'Right, lost', 'Not judged yet'];
  return `${sentences.join(' ')}\n\n<details>\n<summary>By finding</summary>\n\n${table(columns, rows)}\n\n</details>`;
}

/** Writes a link to a page of a real document. */
function linksTo({ sources }) {
  const addresses = new Map(sources.flatMap(({ source, commit, files }) => {
    return Object.keys(files).map((path) => [`${new URL(source).pathname.slice(1)}/${path}`, addressOf(source, commit, path)]);
  }));
  return ({ file, page }) => `[${file.split('/').at(-1)}](${addresses.get(file)})${page ? `, p. ${page}` : ''}`;
}

/** The places where PAVE is wrong, or where the answer is still open, by what is the matter there. */
export function judgedPlaces(kinds, documents) {
  const linkOf = linksTo(documents);
  const says = { wrong: 'Wrong', lost: 'Right, but no longer reported', unclear: 'Unclear', open: 'Not judged yet' };
  const rows = Object.entries(says).flatMap(([part, name]) => kinds.flatMap(({ id, [part]: places }) => {
    const reasons = Map.groupBy(places, ({ why }) => why ?? '');
    return [...reasons].map(([why, own]) => [name, `\`${id}\``, why, own.map(linkOf).join(', ')]);
  }));
  return rows.length ? table(['Judgement', 'Finding', 'Why', 'Where'], rows) : 'None.';
}

/** The mistakes of each kind with their outcomes: first the kinds of which PAVE misses the most. */
function mistakesByKind(pages, kinds) {
  const mistakes = pages.flatMap(({ file, page, mistakes: own }) => own.map((mistake) => ({ file, page, ...mistake })));
  const count = (own, outcome) => own.filter((mistake) => mistake.outcome === outcome).length;
  return [...Map.groupBy(mistakes, ({ kind }) => kind)]
    .map(([kind, own]) => ({ is: kinds[kind].is, own, counts: OUTCOMES.map((outcome) => count(own, outcome)) }))
    .sort((a, b) => a.counts[0] - a.own.length - (b.counts[0] - b.own.length) || b.own.length - a.own.length || (a.is < b.is ? -1 : 1));
}

const minute = (time) => time.replace('T', ' ').replace('Z', ' UTC');

/** How many of the mistakes on whole pages PAVE finds, by the drawing of the pages and by what is wrong. */
export function pagesTable(pageSets, kinds, history) {
  const sets = pageSets.map(({ drawn, pages }, i) => {
    const totals = totalsOfPages(pages);
    const all = allMistakes(totals);
    const first = whenDrawn(history, drawn, i);
    return { drawn, totals, all, first: first ? `${first.found} (${percent(first.found, all)})` : '' };
  }).reverse();
  const [{ totals, all, first }] = sets;
  const checked = sets.reduce((sum, set) => sum + set.totals.checked, 0);
  const sentences = [
    `**PAVE finds ${totals.found} of ${all} mistakes on the ${totals.pages} newest pages at their place (${percent(totals.found, all)}).**`,
    ...(first ? [`It was ${first} when they were drawn, before a rule could be made for them.`] : []),
    `For ${totals.unplaced} others, it only says that the document has such a mistake. It misses ${totals.missed}. Pages checked by a person: ${checked}.`,
  ];
  const outcomes = ['Found without the place', 'Missed'];
  const rows = sets.map(({ drawn, totals: own, all: count, first: before }) => {
    return [minute(drawn), own.pages, count, before, `${own.found} (${percent(own.found, count)})`, own.unplaced, own.missed];
  });
  const byKind = mistakesByKind(pageSets.flatMap(({ pages }) => pages), kinds).map(({ is, own, counts }) => [is, own.length, ...counts]);
  return [
    sentences.join(' '),
    table(['Pages drawn on', 'Pages', 'Mistakes', 'Found when they were drawn', 'Found now', ...outcomes], rows),
    `On all these pages:\n\n${table(['What is wrong', 'Mistakes', 'Found', ...outcomes], byKind)}`,
  ].join('\n\n');
}

/** The same question for PAVE and veraPDF about the mistakes of each set, of which the last one is the newest. */
export function namedTable(sets, kinds, version, documents) {
  const all = sets.flat();
  const count = (mistakes, by) => mistakes.filter((mistake) => mistake[by]).length;
  const rowsOf = (pages, mistakes) => [['a failure of PDF/UA', 'fails'], ['any finding', 'names']].map(([what, by]) => {
    return [`${pages}: ${what}`, ...[by, 'veraPDF'].map((one) => `${count(mistakes, one)} of ${mistakes.length}`)];
  });
  const byKind = [...Map.groupBy(all, ({ kind }) => kind)]
    .map(([kind, own]) => [kinds[kind].is, own.length, ...['fails', 'names', 'veraPDF'].map((by) => count(own, by))])
    .sort((a, b) => b[4] - a[4] || b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  const linkOf = linksTo(documents);
  const other = all.filter((mistake) => mistake.veraPDF && !mistake.names);
  const unread = all.filter(({ isUnread }) => isUnread);
  const columns = ['What is wrong', 'Mistakes', 'PAVE: a failure of PDF/UA', 'PAVE: any finding', 'veraPDF'];
  return [
    table(['Mistakes that the report names', 'PAVE', `veraPDF ${version}`], [...rowsOf('The newest pages', sets.at(-1)), ...rowsOf('All pages', all)]),
    `Only veraPDF names ${other.length} of them${other.length ? `: ${other.map((mistake) => `${mistake.what} (${linkOf(mistake)})`).join(' ')}` : '.'}`,
    ...(unread.length ? [`veraPDF cannot read ${[...new Set(unread.map(linkOf))].join(' and ')}, so it names none of the ${unread.length} mistakes there.`] : []),
    `<details>\n<summary>By what is wrong, on all pages</summary>\n\n${table(columns, byKind)}\n\n</details>`,
  ].join('\n\n');
}

/** Each mistake without a finding at its place, by what is wrong and by page. */
export function missedMistakes(pages, kinds, documents) {
  const linkOf = linksTo(documents);
  const rows = mistakesByKind(pages, kinds).flatMap(({ is, own }) => {
    const byPage = Map.groupBy(own.filter(({ outcome }) => outcome !== 'found'), linkOf);
    return [...byPage].map(([link, mistakes]) => [is, mistakes.length, link, mistakes.map(({ what, bounds }) => `${what} (${bounds.join(' ')})`).join('<br>')]);
  });
  return rows.length ? table(['What is wrong', 'Count', 'Where', 'What it is (left, bottom, right, top)'], rows) : 'None.';
}

function historyTable(sets, history) {
  const cell = (totals) => {
    if (!totals) return ['', ''];
    // Without clauses in the reports, nobody can say what a finding is about.
    return [totals.found === null ? `(${totals.other})` : totals.found, totals.clean];
  };
  // The newest pages, and all others together.
  const pagesCells = (line) => {
    const all = pagesOfLine(line);
    return [all.slice(-1), all.slice(0, -1)].map((own) => {
      const sum = (count) => own.reduce((total, totals) => total + count(totals), 0);
      return own.length ? `${sum(({ found }) => found)} of ${sum(allMistakes)}` : '';
    });
  };
  const names = Object.keys(sets);
  const columns = ['Date', 'Change', ...names.flatMap((set) => [`${LABELS[set]}: found of ${sets[set].wrong}`, `${LABELS[set]}: pass of ${sets[set].right}`]), 'Documents: also in PAVE, of the clauses that fail in veraPDF', 'Documents: only in PAVE', 'Judged places: right ones that are reported', 'Judged places: wrong ones that are reported', 'Newest pages: mistakes found at their place', 'Earlier pages: the same'];
  const rows = [...history].reverse().map((line) => [
    day(line.date),
    line.commit ? `[${line.what}](${REPOSITORY}/commit/${line.commit})` : line.what ?? '',
    ...names.flatMap((set) => cell(line[set])),
    ...(line.documents ? [`${line.documents.both} of ${line.documents.both + line.documents.verapdf}`, line.documents.pave] : ['', '']),
    ...(line.judged ? [`${line.judged.right} of ${line.judged.right + line.judged.lost}`, `${line.judged.wrong} of ${line.judged.wrong + line.judged.solved}`] : ['', '']),
    ...pagesCells(line),
  ]);
  return table(columns, rows);
}

const DAY = 86_400_000;

/** Up to five days for the time axis. */
export function daysFor(first, last) {
  const [from, to] = [Math.floor(first / DAY), Math.ceil(last / DAY)];
  const step = [1, 2, 7, 14, 30, 91, 182, 365, 730, 3650].find((days) => (to - from) / days <= 4);
  const days = [];
  for (let at = from; at <= to; at += step) days.push(at * DAY);
  return days;
}

const allMistakes = ({ found, unplaced, missed }) => found + unplaced + missed;

/** The share of the wrong files or of the right ones that a line of the history has for a set or for the newest pages, if it does. */
function shareOf(sets, line, name, part) {
  const totals = name === 'pages' ? pagesOfLine(line).at(-1) : line[name];
  if (!totals || totals[part] === null) return null;
  return totals[part] / (name === 'pages' ? allMistakes(totals) : sets[name][part === 'found' ? 'wrong' : 'right']);
}

/** Two charts next to each other, with a line for each set, and one for the mistakes on whole pages. */
export function chart(sets, history) {
  const [width, height] = [820, 330];
  const plot = { top: 74, bottom: 282, width: 262 };
  const lines = history.map((line) => ({ time: Date.parse(line.date), line }));
  const days = daysFor(lines[0].time, lines.at(-1).time);
  const [from, to] = [Math.min(days[0], lines[0].time), Math.max(days.at(-1), lines.at(-1).time)];
  const y = (share) => plot.bottom - share * (plot.bottom - plot.top);
  const names = Object.keys(sets);
  const panels = [
    { left: 44, title: 'Mistakes found', part: 'found', own: [...names, 'pages'] },
    { left: 452, title: 'Right files that pass', part: 'clean', own: names },
  ];
  const last = lines.at(-1).line;
  const drawn = panels.map(({ left, title, part, own }) => {
    const x = (time) => left + ((time - from) / (to - from)) * plot.width;
    const right = left + plot.width;
    const grid = [0, 0.25, 0.5, 0.75, 1].map((share) => {
      const at = y(share).toFixed(1);
      return `<path class="${share ? 'grid' : 'axis'}" d="M${left} ${at}H${right}"/><text class="tick" x="${left - 6}" y="${(y(share) + 4).toFixed(1)}" text-anchor="end">${share * 100}</text>`;
    });
    const ticks = days.map((time) => `<text class="tick" x="${x(time).toFixed(1)}" y="${plot.bottom + 18}" text-anchor="middle">${new Date(time).toISOString().slice(5, 10)}</text>`);
    const ends = own.map((set) => ({ set, share: shareOf(sets, last, set, part) }));
    // Names at the ends keep a distance from each other.
    const places = [...ends].sort((a, b) => b.share - a.share).map((end) => ({ ...end, at: y(end.share) + 4 }));
    for (let i = 1; i < places.length; i += 1) places[i].at = Math.max(places[i].at, places[i - 1].at + 32);
    const series = own.map((set) => {
      const shares = lines.map(({ time, line }) => [time, shareOf(sets, line, set, part)]);
      const points = shares.filter(([, share]) => share !== null).map(([time, share]) => [x(time), y(share)]);
      const steps = points.map(([a, b], i) => (i ? `H${a.toFixed(1)}V${b.toFixed(1)}` : `M${a.toFixed(1)} ${b.toFixed(1)}`)).join('');
      const [endX, endY] = points.at(-1);
      const place = places.find((one) => one.set === set);
      return `<path class="line ${set}" d="${steps}"/><circle class="ring" cx="${endX.toFixed(1)}" cy="${endY.toFixed(1)}" r="6"/><circle class="dot ${set}" cx="${endX.toFixed(1)}" cy="${endY.toFixed(1)}" r="4"/>`
        + `<text class="value" x="${right + 12}" y="${place.at.toFixed(1)}">${percent(shareOf(sets, last, set, part), 1)}</text><text class="tick" x="${right + 12}" y="${(place.at + 14).toFixed(1)}">${LABELS[set]}</text>`;
    });
    return `<text class="title" x="${left}" y="54">${title}, %</text>${grid.join('')}${ticks.join('')}${series.join('')}`;
  });
  const key = [...names, 'pages'].map((set, i) => `<path class="line ${set}" d="M${44 + i * 110} 22h18"/><text class="name" x="${68 + i * 110}" y="26">${LABELS[set]}</text>`);
  const text = names.map((set) => `${LABELS[set]}: ${percent(shareOf(sets, last, set, 'found'), 1)} of the wrong files found, ${percent(shareOf(sets, last, set, 'clean'), 1)} of the right files pass.`);
  text.push(`${LABELS.pages}: ${percent(shareOf(sets, last, 'pages', 'found'), 1)} of the mistakes found at their place.`);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}" role="img" aria-labelledby="title about">
<title id="title">Accuracy of PAVE by the date of the change</title>
<desc id="about">On ${day(history.at(-1).date)}: ${text.join(' ')}</desc>
<style>
text{font:12px system-ui,-apple-system,"Segoe UI",sans-serif;fill:#191919}
.title,.value{font-weight:600}.title{font-size:13px}.tick{fill:#595959;font-size:11px}
.back{fill:#fff}.ring{fill:#fff}.grid{stroke:#e7e7e7}.axis{stroke:#c2c2c2}
.line{fill:none;stroke-width:2;stroke-linejoin:round;stroke-linecap:round}
.line.verapdf{stroke:#257de0}.line.techniques{stroke:#c2500f}.line.pages{stroke:#1a9a6c}.dot.verapdf{fill:#257de0}.dot.techniques{fill:#c2500f}.dot.pages{fill:#1a9a6c}
@media(prefers-color-scheme:dark){text{fill:#efefef}.tick{fill:#a8a8a8}.back,.ring{fill:#191919}.grid{stroke:#303030}.axis{stroke:#474747}
.line.verapdf{stroke:#338ced}.line.techniques{stroke:#e76624}.line.pages{stroke:#00a888}.dot.verapdf{fill:#338ced}.dot.techniques{fill:#e76624}.dot.pages{fill:#00a888}}
</style>
<rect class="back" width="${width}" height="${height}" rx="6"/>
${key.join('\n')}
${drawn.join('\n')}
</svg>
`;
}

/** The files that follow from what was measured and the history, as pairs of a path and its content. */
export function pageWith({ sets, results, documents, judged, kinds, pageSets, named }, history) {
  // Lines about other versions of the sets cannot be compared with these.
  const versions = (line) => [...Object.keys(sets), 'documents'].map((set) => line[set]?.set).join();
  const same = history.filter((line) => versions(line) === versions(history.at(-1)));
  const path = join(docs, 'accuracy.md');
  const reasons = currentReasons(results, documents);
  const veraPDF = JSON.parse(readFileSync(VERAPDF, 'utf8'));
  let page = readFileSync(path, 'utf8');
  page = replacePart(page, 'results', resultsTable(sets, same.at(-1)));
  page = replacePart(page, 'comparison', comparison(sets, results, veraPDF));
  page = replacePart(page, 'documents', documentsTable(documents));
  page = replacePart(page, 'clauses', clausesTable(documents));
  page = replacePart(page, 'differences', differencesTable(reasons.documents));
  page = replacePart(page, 'judged', judgedTable(judged));
  page = replacePart(page, 'judged places', judgedPlaces(judged, documents));
  page = replacePart(page, 'pages', pagesTable(pageSets, kinds, same));
  const mistakes = pageSets.map(({ pages }) => namedMistakes(kinds, pages, named, veraPDF.documents));
  page = replacePart(page, 'pages compared', namedTable(mistakes, kinds, veraPDF.version, documents));
  page = replacePart(page, 'missed mistakes', missedMistakes(pageSets.flatMap(({ pages }) => pages), kinds, documents));
  page = replacePart(page, 'open files', openFiles(sets, results, reasons.files, JSON.parse(readFileSync(TECHNIQUES, 'utf8'))));
  page = replacePart(page, 'kept files', keptFiles(sets, results, reasons.files));
  page = replacePart(page, 'history', historyTable(sets, same));
  return [[path, page], [join(docs, 'accuracy.svg'), chart(sets, same)]];
}
