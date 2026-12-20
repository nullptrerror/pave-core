#!/usr/bin/env node
// Standalone tool-neutrality and repo-integrity checker. Zero local imports so tools/pave/ copies work in CI.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const MAX_AGENTS_MD_BYTES = 20 * 1024; // 20 KB cap
const CORE_DIRS = ['rules', 'skills', 'workspace', 'templates', 'agent-skills'];
const CORE_FILES = ['AGENTS.md'];
const SHARED_BEGIN_RE = /^<!-- BEGIN shared rules: pave-skills@([0-9a-f]+) -->$/m;
const SHARED_END_RE = /^<!-- END shared rules -->$/m;

function sha12(text) {
  return crypto.createHash('sha256').update(text.replace(/\r\n/g, '\n'), 'utf8').digest('hex').slice(0, 12);
}

function defaultTermsPath() {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const candidates = [
    path.join(here, 'tool-terms.txt'),
    path.join(here, '..', 'lint', 'tool-terms.txt'),
    path.join(process.cwd(), 'tools', 'pave', 'tool-terms.txt'),
    path.join(process.cwd(), 'lint', 'tool-terms.txt')
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  return null;
}

function loadTerms(termsPath) {
  const resolved = termsPath || defaultTermsPath();
  if (!resolved || !fs.existsSync(resolved)) {
    console.error('neutral-check: tool-terms.txt not found (failing closed)');
    process.exit(2);
  }
  const raw = fs.readFileSync(resolved, 'utf8');
  const regexes = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    regexes.push({ source: line, re: new RegExp(line, 'i') });
  }
  if (regexes.length === 0) {
    console.error('neutral-check: tool-terms.txt has no active patterns (failing closed)');
    process.exit(2);
  }
  return regexes;
}

function collectFiles(dir, prefix, out) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      collectFiles(full, rel, out);
    } else if (entry.isFile()) {
      out.push({ rel, full });
    }
  }
}

function isBinary(buf) {
  const len = Math.min(buf.length, 8192);
  for (let i = 0; i < len; i++) {
    if (buf[i] === 0) return true;
  }
  return false;
}

function checkNeutrality(repoDir, terms) {
  const files = [];
  for (const f of CORE_FILES) {
    const full = path.join(repoDir, f);
    if (fs.existsSync(full) && fs.statSync(full).isFile()) {
      files.push({ rel: f, full });
    }
  }
  for (const d of CORE_DIRS) {
    collectFiles(path.join(repoDir, d), d, files);
  }

  const violations = [];
  for (const { rel, full } of files) {
    const buf = fs.readFileSync(full);
    if (isBinary(buf)) continue;
    const lines = buf.toString('utf8').split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      for (const { re } of terms) {
        if (re.test(lines[i])) {
          violations.push(`${rel}:${i + 1}`);
          break;
        }
      }
    }
  }
  return violations;
}

function checkAgentsAndSync(repoDir) {
  const errors = [];
  const agentsPath = path.join(repoDir, 'AGENTS.md');
  if (!fs.existsSync(agentsPath)) {
    errors.push('AGENTS.md is missing');
    return errors;
  }
  const raw = fs.readFileSync(agentsPath, 'utf8');
  const bytes = Buffer.byteLength(raw, 'utf8');
  if (bytes > MAX_AGENTS_MD_BYTES) {
    errors.push(`AGENTS.md is ${bytes} bytes (limit: ${MAX_AGENTS_MD_BYTES} bytes)`);
  }
  const norm = raw.replace(/\r\n/g, '\n');
  const beginMatch = norm.match(SHARED_BEGIN_RE);
  const endMatch = norm.match(SHARED_END_RE);
  if (!beginMatch || !endMatch) {
    errors.push('AGENTS.md is missing generated shared-rules markers');
    return errors;
  }
  const beginIdx = norm.indexOf(beginMatch[0]) + beginMatch[0].length;
  const endIdx = norm.indexOf(endMatch[0]);
  if (endIdx <= beginIdx) {
    errors.push('AGENTS.md shared-rules markers are out of order');
    return errors;
  }
  const inner = norm.slice(beginIdx, endIdx).trim() + '\n';
  const expectedHash = beginMatch[1];
  const actualHash = sha12(inner);
  if (actualHash !== expectedHash) {
    errors.push(`AGENTS.md shared-rules block drifted (header=${expectedHash}, content=${actualHash}); re-run sync-rules`);
  }
  return errors;
}

function checkRepoAdaptersStandalone(repoDir) {
  const errors = [];
  const agentSkillsDir = path.join(repoDir, 'agent-skills');
  if (!fs.existsSync(agentSkillsDir)) return errors;
  const entries = fs.readdirSync(agentSkillsDir, { withFileTypes: true }).filter((e) => e.isDirectory());
  for (const entry of entries) {
    const srcSkill = path.join(agentSkillsDir, entry.name, 'SKILL.md');
    if (!fs.existsSync(srcSkill)) continue;
    const sharedCopy = path.join(repoDir, '.agents', 'skills', entry.name, 'SKILL.md');
    if (!fs.existsSync(sharedCopy)) {
      errors.push(`missing adapted skill copy: .agents/skills/${entry.name}/SKILL.md`);
    }
    const claudeDir = path.join(repoDir, '.claude');
    if (fs.existsSync(claudeDir)) {
      const claudeCopy = path.join(repoDir, '.claude', 'skills', entry.name, 'SKILL.md');
      if (!fs.existsSync(claudeCopy)) {
        errors.push(`missing adapted skill copy: .claude/skills/${entry.name}/SKILL.md`);
      }
    }
  }
  return errors;
}

function usage() {
  console.log(`Usage: neutral-check [options]
  --repo <dir>         Repository directory to check (default: .)
  --terms <path>       Path to tool-terms.txt
  --check-sync         Also verify AGENTS.md size (<20 KB) and shared-rules block integrity
  --check-adapt        Also verify repo agent-skills/ copies exist in adapted directories`);
}

export function main(argv = process.argv.slice(2)) {
  let repoDir = '.';
  let termsPath = null;
  let checkSync = false;
  let checkAdapt = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      usage();
      return 0;
    } else if (arg === '--repo') {
      repoDir = argv[++i];
    } else if (arg === '--terms') {
      termsPath = argv[++i];
    } else if (arg === '--check-sync' || arg === '--check-agents-size') {
      checkSync = true;
    } else if (arg === '--check-adapt') {
      checkAdapt = true;
    } else if (!arg.startsWith('-')) {
      repoDir = arg;
    } else {
      console.error(`neutral-check: unknown argument: ${arg}`);
      return 2;
    }
  }

  const absRepo = path.resolve(repoDir);
  const terms = loadTerms(termsPath);
  const violations = checkNeutrality(absRepo, terms);

  if (violations.length > 0) {
    for (const v of violations) {
      console.error(`neutral-check: disallowed tool term in ${v}`);
    }
    console.error(`neutral-check: ${violations.length} violation(s) found`);
    return 1;
  }

  if (checkSync) {
    const syncErrors = checkAgentsAndSync(absRepo);
    if (syncErrors.length > 0) {
      for (const e of syncErrors) console.error(`neutral-check: ${e}`);
      return 1;
    }
  }

  if (checkAdapt) {
    const adaptErrors = checkRepoAdaptersStandalone(absRepo);
    if (adaptErrors.length > 0) {
      for (const e of adaptErrors) console.error(`neutral-check: ${e}`);
      return 1;
    }
  }

  return 0;
}

const isDirect = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isDirect) {
  process.exit(main());
}
