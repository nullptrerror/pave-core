#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Shows what a change does to the reports of the test documents, because users will see the same.
//
//   node scripts/changed-reports.mjs                  compares with where the branch left main
//   node scripts/changed-reports.mjs --base <commit>  compares with another commit

import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const GOLDEN = 'fixtures/golden';
const SHOWN = 60;

const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] });

/** The commit where the branch left main, or the last one if there is no other. */
export function baseOfBranch() {
  for (const main of ['upstream/main', 'origin/main', 'main']) {
    try {
      return git('merge-base', 'HEAD', main).trim();
    } catch {
      // This clone has no such branch.
    }
  }
  return 'HEAD';
}

const statusOf = (report) => Object.fromEntries(Object.entries(report?.results ?? {}).map(([standard, { status }]) => [standard, status]));

/** Each finding as one line, with the places where it is. */
function findingsOf(report) {
  return (report?.issues ?? []).map(({ id, status, caption, occurrenceCount, occurrences = [] }) => {
    const context = occurrences[0]?.context;
    const places = occurrenceCount > 1 ? `${occurrenceCount} times` : '';
    return `${status} \`${id}\`: ${[caption, context, places].filter(Boolean).join('; ')}`;
  });
}

/** What is different between two reports, as lines of a list. */
export function changesOf(before, after) {
  const lines = [];
  const [was, is] = [statusOf(before), statusOf(after)];
  for (const standard of before && after ? Object.keys(is) : []) {
    if (was[standard] !== is[standard]) lines.push(`${standard}: ${was[standard]} → ${is[standard]}`);
  }
  const [old, now] = [findingsOf(before), findingsOf(after)];
  lines.push(...old.filter((line) => !now.includes(line)).map((line) => `gone: ${line}`));
  lines.push(...now.filter((line) => !old.includes(line)).map((line) => `new: ${line}`));
  if (!lines.length && !before && after) lines.push('no findings');
  else if (!lines.length && JSON.stringify(before) !== JSON.stringify(after)) lines.push('other fields of the report');
  return lines;
}

/** The changes of all reports as Markdown. */
export function describe(reports) {
  const parts = [];
  for (const [name, before, after] of reports) {
    const lines = changesOf(before, after);
    const title = before ? (after ? name : `${name} (deleted)`) : `${name} (new)`;
    if (lines.length || !before || !after) parts.push([`**${title}**`, '', ...lines.map((line) => `- ${line}`)].join('\n'));
  }
  if (!parts.length) return 'The reports of all test documents are the same as before.';
  const more = parts.length > SHOWN ? [`And ${parts.length - SHOWN} more.`] : [];
  return [`### Reports of test documents that change: ${parts.length}`, ...parts.slice(0, SHOWN), ...more].join('\n\n');
}

/** The reports that are not the same as in a commit: [name, before, after]. */
export function reportsSince(base) {
  const changed = git('diff', '--name-only', base, '--', GOLDEN).split('\n').filter(Boolean).map((path) => path.split('/').at(-1));
  const added = git('ls-files', '--others', '--exclude-standard', '--', GOLDEN).split('\n').filter(Boolean).map((path) => path.split('/').at(-1));
  const there = new Set(readdirSync(join(root, GOLDEN)));
  return [...new Set([...changed, ...added])].sort().map((name) => {
    let before;
    try {
      before = JSON.parse(git('show', `${base}:${GOLDEN}/${name}`));
    } catch {
      // The document is new.
    }
    const after = there.has(name) ? JSON.parse(readFileSync(join(root, GOLDEN, name), 'utf8')) : undefined;
    return [name.replace(/\.json$/, ''), before, after];
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [option, commit] = process.argv.slice(2);
  if (option && (option !== '--base' || !commit)) throw new Error(`Unknown or incomplete option: ${option}`);
  const text = describe(reportsSince(commit ?? baseOfBranch()));
  console.log(text);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`);
}
