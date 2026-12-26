#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Compares reports with what others say about public test files (docs/accuracy.md).
//
//   node scripts/accuracy.mjs --pave <program>            shows the results
//   node scripts/accuracy.mjs --pave <program> --write    also writes them to accuracy/ and docs/
//   node scripts/accuracy.mjs --pave <program> --check    fails if the written results are old
//
// --sets <folder>    where the test files are, or are downloaded to (target/accuracy)
// --what <text>      what changed, for the history
// --before <folder>  has earlier results to compare with, instead of accuracy
//
// accuracy/sets.json names the sets and the version of each, accuracy/documents.json the real
// documents, accuracy/judged.json what somebody saw at places in them, and accuracy/pages.json what is
// wrong on whole pages. All versions of PAVE are measured with the same files and counted in the same
// way, so their figures can be compared. accuracy/common.json gets how common each finding is.

import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { changedDocuments, idOf, measureDocuments, totalsOfDocuments, writtenDocuments } from './accuracy-documents.mjs';
import { idOfJudged, judgedKinds, readJudged, reportsByName, totalsOfJudged } from './accuracy-judged.mjs';
import { pageWith } from './accuracy-page.mjs';
import { figuresOfPages, judgedPages, readPages, totalsOfPages } from './accuracy-pages.mjs';
import { readReasons, reasonsOfDocuments } from './accuracy-reasons.mjs';
import { commonFindings } from './findings.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const read = (path) => JSON.parse(readFileSync(path, 'utf8'));
const RESULTS = join(root, 'accuracy/results.json');
export const HISTORY = join(root, 'accuracy/history.jsonl');
const DOCUMENTS = join(root, 'accuracy/documents.json');
/** In how many of the real documents each finding is, for docs/findings.json and the website. */
const COMMON = join(root, 'accuracy/common.json');

/** What can happen to a file, from the best to the worst for each kind. */
const OF_WRONG = ['found', 'other', 'missed'];
const OF_RIGHT = ['clean', 'alarm'];

const ruleOf = (id) => id.split('/')[0];
const isAdvice = (issue) => issue.standards.every((standard) => standard === 'quality');

/** The findings, and those that are no failure of a standard with what they are. */
function idsOf(issues) {
  const kind = (issue) => (isAdvice(issue) ? ' (advice)' : issue.status === 'warning' ? ' (warning)' : '');
  return [...new Set(issues.map((issue) => issue.id + kind(issue)))].sort();
}

/** Clauses of PDF/UA-1 that only say that another one counts too. veraPDF names that one as well. */
const SENDS_TO = { '7.18.7': '7.11' };

/**
 * Whether one of the references is the clause of this part of PDF/UA. Clause 5 of both parts is
 * about the entry that says which part a file belongs to. Without a right one, a file is checked
 * against the other part, so either counts.
 */
export function citesClause(references, part, clause) {
  const parts = clause === '5' ? '12' : part;
  const clauses = [clause, part === '1' && SENDS_TO[clause]];
  return (references ?? []).some((reference) => {
    const [, ofPart, ofClause] = /^ISO 14289-(\d):\d+, ([\d.]+)$/.exec(reference) ?? [];
    return ofPart && parts.includes(ofPart) && clauses.includes(ofClause);
  });
}

function judge(isWrong, issues, isAbout, isFailure) {
  if (!issues) return [isWrong ? 'missed' : 'alarm', 'not scanned'];
  if (!isWrong) {
    const failed = issues.filter((issue) => issue.status === 'failed' && isFailure(issue));
    return failed.length ? ['alarm', ...idsOf(failed)] : ['clean'];
  }
  const counted = issues.filter((issue) => ['failed', 'warning'].includes(issue.status));
  const about = counted.filter(isAbout);
  if (about.length) return ['found', ...idsOf(about)];
  const others = counted.filter(isFailure);
  return others.length ? ['other', ...idsOf(others)] : ['missed'];
}

/** The names say the clause, and whether the file conforms: PDF_UA-1/7.1 General/7.1-t05-fail-d.pdf */
export function judgeVeraPdf(name, issues) {
  const match = /(?:^|\/)PDF_UA-([12])\/.*?([\d.]+)-t\d+-(pass|fail)-[^/]*\.pdf$/.exec(name);
  if (!match) return null;
  const [, part, clause, verdict] = match;
  const isOfPdfUa = (issue) => issue.standards.includes('pdfua');
  const isAbout = (issue) => isOfPdfUa(issue) && citesClause(issue.references, part, clause);
  return judge(verdict === 'fail', issues, isAbout, isOfPdfUa);
}

/** The names of wrong files have an F: UA1_Tpdf-G4_F01.pdf. techniques.json has the rules about each. */
export function judgeTechnique(name, issues, expected) {
  const id = /UA1_Tpdf-([A-Z]\d?_F?\d+)\.pdf$/.exec(basename(name))?.[1];
  if (!id) return null;
  const isWrong = /_F\d+$/.test(id);
  if (isWrong && !expected[id]) throw new Error(`accuracy/techniques.json has nothing about ${id}`);
  if (isWrong && expected[id].skip) return null;
  const isAbout = (issue) => expected[id].rules.includes(ruleOf(issue.id));
  return judge(isWrong, issues, isAbout, (issue) => !isAdvice(issue));
}

/** How many files have each outcome, and how many are found because a standard fails. */
export function totalsOf(files) {
  const totals = { found: 0, byFailure: 0, other: 0, missed: 0, clean: 0, alarm: 0 };
  for (const [outcome, ...ids] of Object.values(files)) {
    totals[outcome] += 1;
    if (outcome === 'found' && ids.some((id) => !id.endsWith(')'))) totals.byFailure += 1;
  }
  return totals;
}

/** The files whose outcome is another one than before. */
export function difference(before, after) {
  const found = { better: [], worse: [] };
  const rank = (outcome) => Math.max(OF_WRONG.indexOf(outcome), OF_RIGHT.indexOf(outcome));
  for (const [set, { files }] of Object.entries(after)) {
    for (const [name, [outcome, ...ids]] of Object.entries(files)) {
      const old = before[set]?.files[name]?.[0];
      if (!old || old === outcome) continue;
      const list = rank(outcome) < rank(old) ? found.better : found.worse;
      list.push([set, name, old, outcome, ids.join(', ')]);
    }
  }
  return found;
}

export const readHistory = () => (existsSync(HISTORY) ? readFileSync(HISTORY, 'utf8').trim().split('\n').filter(Boolean).map((line) => JSON.parse(line)) : []);

export const writtenHistory = (history) => history.map((line) => `${JSON.stringify(line)}\n`).join('');

/** The figures as they are in a line of the history, with the version of the files that they count. */
export const figuresOfLine = (figures) => Object.fromEntries(Object.entries(figures).map(([part, { commit, totals }]) => [part, { set: commit.slice(0, 7), ...totals }]));

/** Adds a line for these results, if a figure is another one than in the last line. */
export function addToHistory(history, results, date, what) {
  const line = { date, ...(what && { what }), ...figuresOfLine(results) };
  const figures = ({ date: _, commit: __, what: ___, ...rest }) => JSON.stringify(rest);
  return history.length && figures(history.at(-1)) === figures(line) ? history : [...history, line];
}

/**
 * A line gets its commit once it is on the main branch, because nobody knows it before.
 * `commitOf` finds the one that added a text to the history.
 */
export function withCommits(history, commitOf) {
  return history.map((line) => {
    const commit = line.commit ?? commitOf(`"date":"${line.date}"`);
    if (!commit) return line;
    const { date, commit: _, ...rest } = line;
    return { date, commit, ...rest };
  });
}

/** The first commit on the main branch that has a text in the history. */
export function commitOnMain(text) {
  const args = ['-C', root, 'log', 'origin/main', '--reverse', '--format=%h', `-S${text}`, '--', 'accuracy/history.jsonl'];
  return spawnSync('git', args, { encoding: 'utf8' }).stdout.split('\n')[0];
}

/**
 * Downloads some folders of a repository, or the files that patterns name, unless they are there, and
 * makes sure that they are of this commit.
 */
export function fetchSet(folder, { source, commit, folders, patterns }) {
  const run = (input, ...args) => execFileSync('git', ['-C', folder, '-c', 'core.longpaths=true', ...args], { encoding: 'utf8', input }).trim();
  const git = (...args) => run('', ...args);
  if (!existsSync(join(folder, '.git'))) {
    console.error(`Downloading ${source}`);
    mkdirSync(folder, { recursive: true });
    git('init', '--quiet');
    git('remote', 'add', 'origin', source);
    // A PDF without binary data would get other line ends on Windows.
    writeFileSync(join(folder, '.git/info/attributes'), '* -text -filter\n');
    if (folders) git('sparse-checkout', 'set', ...folders);
  }
  // Without a new line at the end, git leaves the last one out.
  if (patterns) run(patterns.map((pattern) => `${pattern}\n`).join(''), 'sparse-checkout', 'set', '--no-cone', '--stdin');
  const isThere = () => spawnSync('git', ['-C', folder, 'rev-parse', '--verify', '--quiet', 'HEAD'], { encoding: 'utf8' }).stdout.trim() === commit;
  if (!isThere()) {
    git('fetch', '--quiet', '--depth', '1', '--filter=blob:none', 'origin', commit);
    git('checkout', '--quiet', '--force', commit);
  }
  if (git('status', '--porcelain')) throw new Error(`${folder} has changed files. Delete it to download it again.`);
}

/** Scans all files with one process, and returns the findings of each, or null without a report. */
function scan(pave, paths) {
  const temporary = mkdtempSync(join(tmpdir(), 'pave-accuracy-'));
  try {
    const output = (i) => join(temporary, `${i}.json`);
    const input = paths.map((path, i) => `${path}\t${output(i)}\n`).join('');
    const run = spawnSync(pave, ['--batch', '--minify'], { input, encoding: 'utf8', maxBuffer: 1 << 28 });
    if (run.error) throw run.error;
    return paths.map((_, i) => (existsSync(output(i)) ? read(output(i)).issues : null));
  } finally {
    rmSync(temporary, { recursive: true });
  }
}

/** The results for all sets. `scanAll` returns the findings of each path. */
export function measure(sets, folder, scanAll, expected = read(join(root, 'accuracy/techniques.json'))) {
  const judges = { verapdf: judgeVeraPdf, techniques: (name, issues) => judgeTechnique(name, issues, expected) };
  const results = {};
  for (const [set, { commit, wrong, right }] of Object.entries(sets)) {
    const all = readdirSync(join(folder, set), { recursive: true }).map((name) => name.replaceAll('\\', '/'));
    // A name that says nothing is left out before the scan.
    const names = all.filter((name) => name.endsWith('.pdf') && judges[set](name, [])).sort();
    const reports = scanAll(names.map((name) => join(folder, set, name)));
    const files = Object.fromEntries(names.map((name, i) => [name, judges[set](name, reports[i])]));
    const totals = totalsOf(files);
    const [wrongFiles, rightFiles] = [OF_WRONG, OF_RIGHT].map((list) => list.reduce((sum, outcome) => sum + totals[outcome], 0));
    if (wrongFiles !== wrong || rightFiles !== right) {
      throw new Error(`${set} has ${wrongFiles} wrong and ${rightFiles} right files, and not ${wrong} and ${right} as in sets.json`);
    }
    results[set] = { commit, totals, files };
  }
  return results;
}

/** One line for each file, so that a change of the results is easy to read. */
export function writtenResults(results) {
  const sets = Object.entries(results).map(([set, { commit, totals, files }]) => {
    const lines = Object.entries(files).map(([name, outcome]) => `      ${JSON.stringify(name)}: ${JSON.stringify(outcome)}`);
    return `  "${set}": {\n    "commit": "${commit}",\n    "totals": ${JSON.stringify(totals)},\n    "files": {\n${lines.join(',\n')}\n    }\n  }`;
  });
  return `{\n${sets.join(',\n')}\n}\n`;
}

function table(columns, rows) {
  const line = (cells) => `| ${cells.join(' | ')} |`;
  return [line(columns), line(columns.map(() => '---')), ...rows.map(line)].join('\n');
}

function documentsSummary(before, after) {
  const { files, same, both, verapdf, pave } = totalsOfDocuments(after.sources);
  const parts = [
    '## Real documents, compared with veraPDF',
    table(['Documents', 'Without a difference', 'Clauses that fail in both', 'Only in veraPDF', 'Only in PAVE'], [[files, same, both, verapdf, pave]]),
  ];
  const changes = changedDocuments(before, after);
  const SHOWN = 100;
  const rows = changes.slice(0, SHOWN).map(([source, path, what]) => [source.split('/').slice(-2).join('/'), path, what]);
  parts.push(changes.length ? `### Changed: ${changes.length}\n\n${table(['Source', 'File', 'What changed'], rows)}` : 'Each document has the same result as before.');
  const { unknown } = reasonsOfDocuments(readReasons().documents, after);
  if (unknown.length) {
    const places = unknown.slice(0, SHOWN).map(({ only, clause, findings, path }) => [clause, only === 'pave' ? 'PAVE' : 'veraPDF', path, findings.join(', ')]);
    parts.push(`### Differences that nobody has looked at: ${unknown.length}`, 'What you find out belongs into `accuracy/reasons.json`.', table(['Clause', 'Only in', 'File', 'Findings'], places));
  }
  return parts.join('\n\n');
}

const SAYS = { lost: 'Right, but no longer reported', solved: 'Wrong, and no longer reported', open: 'Not judged yet' };

/** What a change does to the judged places, and which ones somebody still has to look at. */
function judgedSummary(kinds) {
  const { right, wrong, unclear, lost, solved, open } = totalsOfJudged(kinds);
  const rows = kinds.flatMap((kind) => ['lost', 'solved', 'open'].flatMap((part) => kind[part].map((place) => {
    return [SAYS[part], `\`${kind.id}\``, place.file, place.page ?? '', place.bounds?.join(' ') ?? '', place.context ?? place.element ?? ''];
  })));
  const parts = [
    '## Findings that only PAVE has',
    table(['Right', 'Wrong', 'Unclear', SAYS.lost, SAYS.solved, SAYS.open], [[right, wrong, unclear, lost, solved, open]]),
  ];
  if (rows.length) parts.push(table(['Judgement', 'Finding', 'File', 'Page', 'Left, bottom, right, top', 'What it is about'], rows));
  if (open) parts.push('What you see at the places without a judgement belongs into `accuracy/judged.json`.');
  return parts.join('\n\n');
}

/** What PAVE says about the mistakes on whole pages. */
function pagesSummary(pageSets) {
  const totals = [...pageSets].reverse().map(({ drawn, pages }) => {
    const { found, unplaced, missed } = totalsOfPages(pages);
    return [drawn, pages.length, found, unplaced, missed];
  });
  const rest = Map.groupBy(pageSets.flatMap(({ pages }) => pages).flatMap((page) => page.rest), ({ id }) => id);
  const rows = [...rest].map(([id, places]) => [`\`${id}\``, places.length, places[0].file, places[0].page]).sort(([a], [b]) => (a < b ? -1 : 1));
  return [
    '## Mistakes on whole pages',
    table(['Drawn', 'Pages', 'Found', 'Found without the place', 'Missed'], totals),
    `<details>\n<summary>What PAVE reports there besides</summary>\n\n${table(['Finding', 'Places', 'Example', 'Page'], rows)}\n\n</details>`,
  ].join('\n\n');
}

/** Everything that is measured for a program, and `figures` with the totals of each part. */
export function measureAll(pave, folder) {
  const sets = read(join(root, 'accuracy/sets.json'));
  for (const [set, about] of Object.entries(sets)) fetchSet(join(folder, set), about);
  const scanAll = (paths) => scan(pave, paths);
  const results = measure(sets, folder, scanAll);
  let reports;
  const documents = measureDocuments(read(DOCUMENTS), folder, (paths) => (reports = scanAll(paths)));
  const named = reportsByName(documents.sources, reports);
  const judgements = readJudged();
  const judged = judgedKinds(judgements, named);
  const { kinds, sets: drawings } = readPages();
  const pageSets = drawings.map(({ drawn, pages }) => ({ drawn, pages: judgedPages(kinds, pages, named) }));
  const figures = {
    ...results,
    documents: { commit: idOf(documents), totals: totalsOfDocuments(documents.sources) },
    judged: { commit: idOfJudged(judgements), totals: totalsOfJudged(judged) },
    ...figuresOfPages(pageSets),
  };
  return { sets, results, documents, judged, kinds, pageSets, common: commonFindings(reports), named, figures };
}

function summary(results, before) {
  const rows = Object.entries(results).map(([set, { totals }]) => [set, ...Object.values(totals)]);
  const parts = ['## Accuracy', table(['Set', 'Found', 'By a failure', 'Only other findings', 'Missed', 'Right files that pass', 'Right files that fail'], rows)];
  const { better, worse } = difference(before, results);
  for (const [title, list] of [['Better', better], ['Worse', worse]]) {
    if (list.length) parts.push(`### ${title}: ${list.length}`, table(['Set', 'File', 'Before', 'Now', 'Findings'], list));
  }
  if (!better.length && !worse.length) parts.push('Each file has the same outcome as before.');
  return parts.join('\n\n');
}

function main() {
  const options = { sets: join(root, 'target/accuracy') };
  const args = process.argv.slice(2);
  while (args.length) {
    const name = args.shift().replace(/^--/, '');
    if (['write', 'check'].includes(name)) options[name] = true;
    else if (['pave', 'sets', 'before', 'what'].includes(name) && args.length) options[name] = args.shift();
    else throw new Error(`Unknown or incomplete option: ${name}`);
  }
  if (!options.pave) throw new Error('--pave is needed: the path of the program.');
  const measured = measureAll(resolve(options.pave), resolve(options.sets));
  const { results, documents, judged, pageSets } = measured;
  const earlier = (path) => {
    const file = options.before ? join(options.before, basename(path)) : path;
    return existsSync(file) ? read(file) : {};
  };
  const text = `${summary(results, earlier(RESULTS))}\n\n${documentsSummary(earlier(DOCUMENTS), documents)}\n\n${judgedSummary(judged)}\n\n${pagesSummary(pageSets)}`;
  console.log(text);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`);

  const before = readHistory();
  const history = addToHistory(options.write ? withCommits(before, commitOnMain) : before, measured.figures, `${new Date().toISOString().slice(0, 16)}Z`, options.what);
  let written;
  try {
    written = pageWith(measured, history);
  } catch (error) {
    console.error(`\n${error.message}`);
    process.exitCode = 1;
    return;
  }
  const outputs = [
    [RESULTS, writtenResults(results)],
    [DOCUMENTS, writtenDocuments(documents)],
    [COMMON, `${JSON.stringify(measured.common, null, 2)}\n`],
    [HISTORY, writtenHistory(history)],
    ...written,
  ];
  const old = outputs.filter(([path, content]) => !existsSync(path) || readFileSync(path, 'utf8') !== content);
  if (options.write) for (const [path, content] of old) writeFileSync(path, content);
  if (options.check && old.length) {
    console.error(`\nOld: ${old.map(([path]) => path).join(', ')}\nRun this again with --write, and commit what it changes.`);
    process.exitCode = 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
