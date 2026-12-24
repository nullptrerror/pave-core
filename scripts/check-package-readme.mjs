#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Runs the examples of the README of the npm package, in Chrome and in Node.js, so that they and the
// package that is published are known to work.
//
//   node scripts/check-package-readme.mjs <package folder> [chrome]
//
// The package folder is the one that scripts/prepare-npm-pkg.mjs has prepared.

import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const pkg = resolve(process.argv[2]);
const chrome = process.argv[3] ?? 'google-chrome';
const pdf = fileURLToPath(new URL('../fixtures/pdfs/clean.pdf', import.meta.url));
const folder = mkdtempSync(join(tmpdir(), 'pave-readme-'));

/** The example whose first line is a comment with this name. */
function example(name) {
  const readme = readFileSync(join(pkg, 'README.md'), 'utf8');
  const blocks = [...readme.matchAll(/^```js\n(.*?)^```$/gms)].map((match) => match[1]);
  const found = blocks.find((block) => block.startsWith(`// ${name}\n`));
  assert(found, `The README has no example ${name}`);
  return found;
}

/** What the page does with the examples. It sends the results to this program. */
const PAGE = `<!doctype html><title>Test</title><script type="module">
const outcome = (promise) => promise.then((report) => ({ report }), (error) => ({ error: String(error) }));
const send = (results) => fetch('/results', { method: 'POST', body: JSON.stringify(results) });
try {
  const { scan } = await import('/scan.js');
  const pdf = await (await fetch('/document.pdf')).arrayBuffer();
  const file = new File([pdf], 'document.pdf');
  const stop = new AbortController();
  setTimeout(() => stop.abort(), 5);
  await send({
    scanned: await outcome(scan(file)),
    unreadable: await outcome(scan(new File(['no PDF'], 'text.pdf'))),
    stopped: await outcome(scan(file, stop.signal)),
    stoppedBefore: await outcome(scan(file, AbortSignal.abort())),
  });
} catch (error) {
  await send({ failure: String(error) });
}
</script>`;

const TYPES = { '.js': 'text/javascript', '.wasm': 'application/wasm', '.pdf': 'application/pdf' };

/** The results of the page in Chrome. */
function inChrome() {
  // A bundler does this in an application.
  const forBrowser = (code) => code.replace("'@nxf/pave-core'", "'/package/pave_wasm.js'");
  const files = {
    '/scan.js': () => example('scan.js'),
    '/pave-worker.js': () => forBrowser(example('pave-worker.js')),
    '/document.pdf': () => readFileSync(pdf),
    '/package/pave_wasm.js': () => readFileSync(join(pkg, 'pave_wasm.js')),
    '/package/pave_wasm_bg.wasm': () => readFileSync(join(pkg, 'pave_wasm_bg.wasm')),
  };
  return new Promise((done, fail) => {
    let browser;
    const end = (settle, value) => {
      clearTimeout(timer);
      browser?.kill();
      server.close();
      server.closeAllConnections();
      settle(value);
    };
    const timer = setTimeout(() => end(fail, new Error('Chrome sent no results')), 60_000);
    const server = createServer((request, response) => {
      const { url } = request;
      if (url === '/results') {
        let text = '';
        request.on('data', (part) => { text += part; });
        request.on('end', () => {
          response.end();
          end(done, JSON.parse(text));
        });
      } else if (url === '/') {
        response.setHeader('content-type', 'text/html');
        response.end(PAGE);
      } else if (files[url]) {
        response.setHeader('content-type', TYPES[extname(url)]);
        response.end(files[url]());
      } else {
        response.statusCode = 404;
        response.end();
      }
    });
    server.listen(0, '127.0.0.1', () => {
      const address = `http://127.0.0.1:${server.address().port}/`;
      const profile = `--user-data-dir=${join(folder, 'profile')}`;
      const options = ['--headless=new', '--no-first-run', '--disable-gpu', profile, address];
      browser = spawn(chrome, options, { stdio: 'ignore' });
      browser.on('error', (error) => end(fail, error));
    });
  });
}

/** What the example for Node.js prints. */
function inNode() {
  const modules = join(folder, 'node_modules', '@nxf');
  mkdirSync(modules, { recursive: true });
  symlinkSync(pkg, join(modules, 'pave-core'), 'junction');
  const program = join(folder, 'scan-file.mjs');
  writeFileSync(program, example('scan-file.mjs'));
  return execFileSync(process.execPath, [program, pdf], { encoding: 'utf8' });
}

try {
  const results = await inChrome();
  assert.equal(results.failure, undefined);
  const { report } = results.scanned;
  assert(report, results.scanned.error);
  assert.equal(report.document.fileName, 'document.pdf');
  assert.equal(report.scan.engineCompleted, true);
  assert.equal(report.results.pdfua.status, 'passed');
  assert.match(results.unreadable.error, /cannot be read as a PDF/);
  assert.match(results.stopped.error, /AbortError/);
  assert.match(results.stoppedBefore.error, /AbortError/);
  console.log('Chrome: the examples work.');
  assert.match(inNode(), /pdfua: \{\s+status: 'passed'/);
  console.log('Node.js: the example works.');
} finally {
  // Chrome may still write to its profile. The retries of rmSync do not help, because they only delete
  // the folder again, and not the files that are new in it.
  for (let i = 0; existsSync(folder) && i < 20; i++) {
    try {
      rmSync(folder, { recursive: true, force: true });
    } catch {
      await new Promise((done) => setTimeout(done, 250));
    }
  }
}
