#!/usr/bin/env node
// Standalone clean-side boundary scanner. Zero local imports so copies in tools/pave/ work anywhere.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const ZERO_SHA = '0000000000000000000000000000000000000000';
const SKIP_DIRS = new Set(['.git', 'node_modules', 'target', 'dist', 'pkg', '.pave']);

function parsePatterns(raw) {
  const regexes = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    try {
      regexes.push(new RegExp(line, 'i'));
    } catch {
      console.error('boundary-scan: invalid regular expression in pattern list');
      process.exit(2);
    }
  }
  return regexes;
}

function loadPatterns(patternsFile) {
  if (patternsFile) {
    if (!fs.existsSync(patternsFile)) {
      console.error('boundary-scan: pattern file not found (failing closed)');
      process.exit(2);
    }
    const raw = fs.readFileSync(patternsFile, 'utf8');
    const regexes = parsePatterns(raw);
    if (regexes.length === 0) {
      console.error('boundary-scan: pattern list is empty (failing closed)');
      process.exit(2);
    }
    return regexes;
  }

  if (process.env.BOUNDARY_PATTERNS && process.env.BOUNDARY_PATTERNS.trim().length > 0) {
    const regexes = parsePatterns(process.env.BOUNDARY_PATTERNS);
    if (regexes.length === 0) {
      console.error('boundary-scan: BOUNDARY_PATTERNS has no active patterns (failing closed)');
      process.exit(2);
    }
    return regexes;
  }

  const envPath = process.env.PAVE_BOUNDARY_DENYLIST;
  if (envPath && envPath.trim().length > 0) {
    if (!fs.existsSync(envPath)) {
      console.error('boundary-scan: PAVE_BOUNDARY_DENYLIST file does not exist (failing closed)');
      process.exit(2);
    }
    const raw = fs.readFileSync(envPath, 'utf8');
    const regexes = parsePatterns(raw);
    if (regexes.length === 0) {
      console.error('boundary-scan: PAVE_BOUNDARY_DENYLIST has no active patterns (failing closed)');
      process.exit(2);
    }
    return regexes;
  }

  console.error('boundary-scan: no patterns configured (set BOUNDARY_PATTERNS or PAVE_BOUNDARY_DENYLIST; failing closed)');
  process.exit(2);
}

function hasMatch(text, regexes) {
  for (const re of regexes) {
    if (re.test(text)) return true;
  }
  return false;
}

function isBinaryBuffer(buf) {
  const len = Math.min(buf.length, 8192);
  for (let i = 0; i < len; i++) {
    if (buf[i] === 0) return true;
  }
  return false;
}

function git(args, cwd) {
  return execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'pipe']
  });
}

function walkFiles(rootDir) {
  // Prefer git ls-files (tracked + non-ignored untracked) inside a git repo so gitignored files are skipped.
  try {
    const out = git(['ls-files', '--cached', '--others', '--exclude-standard', '-z'], rootDir);
    return out
      .split('\0')
      .filter(Boolean)
      .map((rel) => rel.replace(/\\/g, '/'))
      .filter((rel) => fs.existsSync(path.join(rootDir, rel)) && fs.statSync(path.join(rootDir, rel)).isFile());
  } catch {
    const results = [];
    function visit(dir, prefix) {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        if (entry.isDirectory()) {
          if (SKIP_DIRS.has(entry.name)) continue;
          visit(path.join(dir, entry.name), prefix ? `${prefix}/${entry.name}` : entry.name);
        } else if (entry.isFile()) {
          results.push(prefix ? `${prefix}/${entry.name}` : entry.name);
        }
      }
    }
    visit(rootDir, '');
    return results;
  }
}

function scanTree(rootDir, regexes, hits) {
  const absRoot = path.resolve(rootDir);
  const files = walkFiles(absRoot);
  for (const rel of files) {
    if (hasMatch(rel, regexes)) {
      hits.push(`${rel}:0 (filename)`);
    }
    const full = path.join(absRoot, rel);
    const buf = fs.readFileSync(full);
    if (isBinaryBuffer(buf)) continue;
    const text = buf.toString('utf8');
    const lines = text.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      if (hasMatch(lines[i], regexes)) {
        hits.push(`${rel}:${i + 1}`);
      }
    }
  }
}

function scanCommit(sha, cwd, regexes, hits) {
  const shortSha = sha.slice(0, 12);
  // Check commit author, committer, and message
  const meta = git(['show', '-s', '--format=%an%n%ae%n%cn%n%ce%n%B', sha], cwd);
  const metaLines = meta.split(/\r?\n/);
  const fieldNames = ['author-name', 'author-email', 'committer-name', 'committer-email'];
  for (let i = 0; i < metaLines.length; i++) {
    if (hasMatch(metaLines[i], regexes)) {
      const label = i < 4 ? fieldNames[i] : `message:${i - 3}`;
      hits.push(`commit ${shortSha} (${label})`);
    }
  }

  // Check changed file names
  const names = git(['diff-tree', '--no-commit-id', '--name-only', '-r', '--root', sha], cwd);
  for (const f of names.split(/\r?\n/).filter(Boolean)) {
    if (hasMatch(f, regexes)) {
      hits.push(`commit ${shortSha} ${f}:0 (filename)`);
    }
  }

  // Check added lines in commit diff
  const patch = git(['show', '--format=', '--unified=0', '--no-color', sha], cwd);
  let curFile = '<unknown>';
  let curLine = 0;
  for (const line of patch.split(/\r?\n/)) {
    if (line.startsWith('+++ b/')) {
      curFile = line.slice(6);
      continue;
    }
    if (line.startsWith('+++ ')) {
      curFile = line.slice(4);
      continue;
    }
    if (line.startsWith('@@ ')) {
      const m = line.match(/\+(\d+)/);
      if (m) curLine = Number.parseInt(m[1], 10);
      continue;
    }
    if (line.startsWith('+') && !line.startsWith('+++')) {
      if (hasMatch(line.slice(1), regexes)) {
        hits.push(`commit ${shortSha} ${curFile}:${curLine}`);
      }
      curLine++;
    }
  }
}

function scanCommitRange(rangeSpec, cwd, regexes, hits) {
  let args;
  if (Array.isArray(rangeSpec)) {
    args = ['rev-list', ...rangeSpec];
  } else {
    args = ['rev-list', rangeSpec];
  }
  let out = '';
  try {
    out = git(args, cwd);
  } catch {
    return;
  }
  const shas = out.split(/\r?\n/).filter(Boolean);
  for (const sha of shas) {
    scanCommit(sha, cwd, regexes, hits);
  }
}

function scanPrePush(cwd, regexes, hits) {
  const stdin = fs.readFileSync(0, 'utf8');
  const lines = stdin.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const scannedShas = new Set();

  for (const line of lines) {
    const parts = line.split(/\s+/);
    if (parts.length < 4) continue;
    const [localRef, localSha, remoteRef, remoteSha] = parts;

    if (localRef && localRef !== '(delete)' && hasMatch(localRef, regexes)) {
      hits.push(`ref ${localRef}:0 (branch name)`);
    }
    if (remoteRef && hasMatch(remoteRef, regexes)) {
      hits.push(`ref ${remoteRef}:0 (remote ref name)`);
    }

    if (!localSha || localSha === ZERO_SHA) continue;

    let revArgs;
    if (!remoteSha || remoteSha === ZERO_SHA) {
      revArgs = ['rev-list', localSha, '--not', '--remotes'];
    } else {
      revArgs = ['rev-list', `${remoteSha}..${localSha}`];
    }

    let out = '';
    try {
      out = git(revArgs, cwd);
    } catch {
      out = git(['rev-list', localSha], cwd);
    }

    for (const sha of out.split(/\r?\n/).filter(Boolean)) {
      if (scannedShas.has(sha)) continue;
      scannedShas.add(sha);
      scanCommit(sha, cwd, regexes, hits);
    }
  }
}

function scanText(text, label, regexes, hits) {
  const lines = text.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    if (hasMatch(lines[i], regexes)) {
      hits.push(`${label}:${i + 1}`);
    }
  }
}

function usage() {
  console.log(`Usage: boundary-scan [options]
  --tree [dir]            Scan working tree files and filenames (default if no mode given)
  --commits <range>       Scan every commit in git revision range (e.g. origin/main..HEAD)
  --pre-push              Read git pre-push hook lines from stdin and scan refs + outgoing commits
  --text                  Scan text from stdin (for GitHub issues/comments/PRs)
  --text-file <path>      Scan text from a file
  --repo <dir>            Working directory for git commands (default: .)
  --patterns-file <path>  Explicit pattern file override (else BOUNDARY_PATTERNS or PAVE_BOUNDARY_DENYLIST)`);
}

export function main(argv = process.argv.slice(2)) {
  let mode = null;
  let treeDir = '.';
  let commitRange = null;
  let textFile = null;
  let repoDir = '.';
  let patternsFile = null;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      usage();
      return 0;
    } else if (arg === '--tree') {
      mode = 'tree';
      if (argv[i + 1] && !argv[i + 1].startsWith('--')) {
        treeDir = argv[++i];
      }
    } else if (arg === '--commits') {
      mode = 'commits';
      commitRange = argv[++i];
    } else if (arg === '--pre-push') {
      mode = 'pre-push';
    } else if (arg === '--text' || arg === '--stdin') {
      mode = 'text';
    } else if (arg === '--text-file') {
      mode = 'text-file';
      textFile = argv[++i];
    } else if (arg === '--repo') {
      repoDir = argv[++i];
    } else if (arg === '--patterns-file') {
      patternsFile = argv[++i];
    } else if (!mode && !arg.startsWith('-')) {
      mode = 'tree';
      treeDir = arg;
    } else {
      console.error(`boundary-scan: unknown argument: ${arg}`);
      return 2;
    }
  }

  if (!mode) mode = 'tree';

  const regexes = loadPatterns(patternsFile);
  const hits = [];

  if (mode === 'tree') {
    scanTree(treeDir, regexes, hits);
  } else if (mode === 'commits') {
    if (!commitRange) {
      console.error('boundary-scan: --commits requires a git range');
      return 2;
    }
    scanCommitRange(commitRange, path.resolve(repoDir), regexes, hits);
  } else if (mode === 'pre-push') {
    scanPrePush(path.resolve(repoDir), regexes, hits);
  } else if (mode === 'text') {
    const text = fs.readFileSync(0, 'utf8');
    scanText(text, 'stdin', regexes, hits);
  } else if (mode === 'text-file') {
    if (!textFile || !fs.existsSync(textFile)) {
      console.error('boundary-scan: --text-file target not found');
      return 2;
    }
    scanText(fs.readFileSync(textFile, 'utf8'), textFile, regexes, hits);
  }

  if (hits.length > 0) {
    for (const hit of hits) {
      console.error(`boundary-scan: hit in ${hit}`);
    }
    console.error(`boundary-scan: ${hits.length} boundary violation(s) found`);
    return 1;
  }

  return 0;
}

const isDirect = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isDirect) {
  process.exit(main());
}
