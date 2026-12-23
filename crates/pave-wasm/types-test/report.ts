// What a program does with a report, compiled in CI against the declarations of the package.
import init, {
  extract_page_leaves,
  scan_pdf,
  scan_pdf_json,
  type Issue,
  type PageLeaves,
  type ScanReport,
} from '@nxf/pave-core';

export async function clauses(bytes: Uint8Array): Promise<string[]> {
  await init();
  const report = scan_pdf(bytes, 'document.pdf');
  if (!report.scan.engineCompleted) {
    throw new Error((report.scan.errors ?? []).join(', '));
  }
  const failures = report.issues.filter((issue: Issue) => issue.status === 'failed');
  return failures.flatMap((issue) => issue.references ?? []);
}

export function summary(bytes: Uint8Array): string {
  const report: ScanReport = JSON.parse(scan_pdf_json(bytes));
  const { pdfuaPart = 1, pdfua, wcag } = report.results;
  const judged: string[] = wcag.coverage.partlyChecked;
  return `${report.scan.status}: PDF/UA-${pdfuaPart} ${pdfua.status}, WCAG ${wcag.status} (${judged.length})`;
}

export function isComplete(bytes: Uint8Array): boolean {
  const { pages } = extract_page_leaves(bytes, 0);
  return pages.every((page: PageLeaves) => page.leavesLeftOut === 0 && !page.errors);
}

// @ts-expect-error: a report is no `any`, so a field that it does not have is an error.
export const wrong = (report: ReturnType<typeof scan_pdf>) => report.engineCompleted;
