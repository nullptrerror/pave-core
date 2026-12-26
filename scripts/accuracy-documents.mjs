// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Compares PAVE with veraPDF on real documents, clause by clause, for docs/accuracy.md.
//
// accuracy/documents.json has the documents of each source, and for each one the clauses of PDF/UA-1
// that fail in both programs, only in veraPDF, or only in PAVE. `unread` are those for which veraPDF
// has no result, so there is nothing to compare. scripts/accuracy.mjs measures PAVE, and
// scripts/accuracy-verapdf.mjs veraPDF.

import { createHash } from 'node:crypto';
import { join } from 'node:path';
import { fetchSet } from './accuracy.mjs';

const byClause = (a, b) => a.localeCompare(b, 'en', { numeric: true });

/** The clauses of PDF/UA-1 that fail, and the findings about each. */
function failedClauses(issues) {
  const clauses = new Map();
  for (const { id, status, standards, references } of issues) {
    if (status !== 'failed' || !standards.includes('pdfua')) continue;
    for (const reference of references ?? []) {
      const clause = /^ISO 14289-1:\d+, ([\d.]+)$/.exec(reference)?.[1];
      if (clause) clauses.set(clause, [...(clauses.get(clause) ?? []), id]);
    }
  }
  return clauses;
}

/** What both programs say about a document. `reference` has the clauses that fail in veraPDF, or null without a result. */
export function compareClauses(reference, issues) {
  if (!reference) return { both: [], verapdf: [], pave: [], unread: true };
  if (!issues) return { both: [], verapdf: [...reference].sort(byClause), pave: ['not scanned'] };
  const clauses = failedClauses(issues);
  const own = [...clauses].filter(([clause]) => !reference.includes(clause));
  return {
    both: reference.filter((clause) => clauses.has(clause)).sort(byClause),
    verapdf: reference.filter((clause) => !clauses.has(clause)).sort(byClause),
    pave: own.map(([clause, ids]) => `${clause} ${[...new Set(ids)].sort().join(', ')}`).sort(byClause),
  };
}

/** The clauses that fail in veraPDF, or null if it cannot read the document. */
export const referenceOf = ({ both, verapdf, unread }) => (unread ? null : [...both, ...verapdf].sort(byClause));

/** `files` are the documents that can be compared. */
export function totalsOfDocuments(sources) {
  const totals = { files: 0, unread: 0, same: 0, both: 0, verapdf: 0, pave: 0 };
  for (const file of sources.flatMap(({ files }) => Object.values(files))) {
    totals[file.unread ? 'unread' : 'files'] += 1;
    if (file.unread) continue;
    totals.same += Number(!file.verapdf.length && !file.pave.length);
    for (const part of ['both', 'verapdf', 'pave']) totals[part] += file[part].length;
  }
  return totals;
}

/**
 * The clauses that fail in a result of veraPDF. A link without a description breaks 7.18.5, and
 * veraPDF names 7.18.1 for it as well. The Matterhorn Protocol leaves links out there (28-004), so
 * 7.18.1 only counts if another annotation has the mistake, or if that is not known.
 */
export function clausesOfVeraPdf({ details }) {
  const isAboutLinks = ({ clause, testNumber, failedChecks, checks }) =>
    clause === '7.18.1' && testNumber === 2 && checks.length === failedChecks && checks.every(({ errorMessage }) => errorMessage.startsWith('Link annotation'));
  const clauses = details.ruleSummaries.filter((rule) => !isAboutLinks(rule)).map(({ clause }) => clause);
  return [...new Set(clauses)].sort(byClause);
}

/** Changes with the files and with what veraPDF says about them, but not with PAVE. */
export function idOf({ veraPDF, sources }) {
  const parts = sources.map(({ source, commit, files }) => [source, commit, Object.entries(files).map(([path, file]) => [path, referenceOf(file)])]);
  return createHash('sha1').update(JSON.stringify([veraPDF, parts])).digest('hex').slice(0, 7);
}

/** A path as a pattern for a sparse checkout that only stands for itself. */
export const patternOf = (path) => `/${path.replace(/[\\*?[\]]/g, '\\$&')}`;

const folderOf = (source) => new URL(source).pathname.slice(1).replace('/', '-');

/** Downloads the documents, and returns the paths of each source. */
export function fetchDocuments(folder, { sources }) {
  return sources.map(({ source, commit, files }) => {
    const own = join(folder, 'documents', folderOf(source));
    fetchSet(own, { source, commit, patterns: Object.keys(files).map(patternOf) });
    return Object.keys(files).map((path) => join(own, path));
  });
}

/** The documents with new results. `resultOf` gets the findings and the clauses that failed in veraPDF. */
export function measureDocuments(documents, folder, scanAll) {
  const paths = fetchDocuments(folder, documents);
  const reports = scanAll(paths.flat());
  let next = 0;
  const sources = documents.sources.map(({ files, ...source }) => ({
    ...source,
    files: Object.fromEntries(Object.entries(files).map(([path, file]) => [path, compareClauses(referenceOf(file), reports[next++])])),
  }));
  return { ...documents, sources };
}

/** One line for each document. */
export function writtenDocuments({ sources, ...head }) {
  const parts = sources.map(({ files, ...about }) => {
    const lines = Object.entries(files).map(([path, file]) => `        ${JSON.stringify(path)}: ${JSON.stringify(file)}`);
    const entries = Object.entries(about).map(([key, value]) => `      ${JSON.stringify(key)}: ${JSON.stringify(value)},\n`);
    return `    {\n${entries.join('')}      "files": {\n${lines.join(',\n')}\n      }\n    }`;
  });
  const entries = Object.entries(head).map(([key, value]) => `  ${JSON.stringify(key)}: ${JSON.stringify(value)},\n`);
  return `{\n${entries.join('')}  "sources": [\n${parts.join(',\n')}\n  ]\n}\n`;
}

/** The documents whose clauses are other ones than before: [source, path, more or fewer differences]. */
export function changedDocuments(before, after) {
  const old = new Map(before?.sources?.flatMap(({ source, files }) => Object.entries(files).map(([path, file]) => [`${source} ${path}`, file])));
  const changes = [];
  for (const { source, files } of after.sources) {
    for (const [path, file] of Object.entries(files)) {
      const was = old.get(`${source} ${path}`);
      if (!was) continue;
      const parts = ['verapdf', 'pave'].flatMap((part) => {
        const name = part === 'pave' ? 'only PAVE' : 'only veraPDF';
        const gone = was[part].filter((clause) => !file[part].includes(clause)).map((clause) => `no longer ${name}: ${clause}`);
        const more = file[part].filter((clause) => !was[part].includes(clause)).map((clause) => `now ${name}: ${clause}`);
        return [...gone, ...more];
      });
      if (parts.length) changes.push([source, path, parts.join('; ')]);
    }
  }
  return changes;
}
