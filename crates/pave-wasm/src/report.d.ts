/** A box on a page in points, from the lower left corner of its coordinate system. */
export interface Bounds {
  left: number;
  bottom: number;
  right: number;
  top: number;
}

/** What is at the place of a finding. */
export interface ElementSnippet {
  kind: 'path' | 'image' | 'text';
  svg?: string;
  /**
   * The image as a `data:` URL, if it is a JPEG. Only at the first of its places, and only as long
   * as the images of a report have at most 12 MiB together.
   */
  imageData?: string;
  text?: string;
}

/** A place of a finding. One without a page is about the whole document. */
export interface Occurrence {
  pageNumber?: number;
  bounds?: Bounds;
  /** What a reader has to know to find or fix the problem. */
  context?: string;
  snippet?: ElementSnippet;
}

export interface Issue {
  /** `<rule>/<finding>`. Match on it, not on the caption, which may be reworded. */
  id: string;
  caption: string;
  /** `not-checked` is no fault of the document for all we know. */
  status: 'failed' | 'warning' | 'not-checked';
  /** The results that the finding counts for. */
  standards: ('pdfua' | 'wcag' | 'quality')[];
  /** The clauses of the standards that the rule comes from. */
  references?: string[];
  occurrenceCount: number;
  /** How many findings there are on each page, by its number. */
  pages?: Record<string, number>;
  /** How many findings are not about a page. */
  documentOccurrences?: number;
  /** The distinct places, at most a million in a report. The numbers above count every finding. */
  occurrences: Occurrence[];
}

export interface ProfileCounts {
  passed: number;
  warned: number;
  failed: number;
  /** Findings that say that something could not be checked. */
  notChecked?: number;
}

export interface ProfileResult {
  status: 'passed' | 'warning' | 'not-checked' | 'failed';
  counts: ProfileCounts;
}

/** The success criteria at the levels A and AA by what happened to them. */
export interface WcagCoverage {
  /** Criteria that rules checked something for. A person has to judge the rest of them. */
  partlyChecked: string[];
  /** Criteria that nothing in the document is about, as far as the rules can tell. */
  nothingToCheck: string[];
  /** Criteria that nothing was checked for. */
  notChecked: string[];
}

export interface WcagResult extends ProfileResult {
  version: string;
  level: string;
  coverage: WcagCoverage;
}

export interface DocumentInfo {
  fileName: string;
  pages: number;
  sizeBytes?: number;
  /** Only in reports of the command line. */
  path?: string;
}

export interface ScanInfo {
  status: 'completed';
  /** Whether every check could be finished. If not, the report is not complete. */
  engineCompleted: boolean;
  durationSeconds: number;
  /** What could not be checked. */
  errors?: string[];
}

export interface ScanResults {
  /** The part of PDF/UA that `pdfua` is about, if it is not part 1. */
  pdfuaPart?: 2;
  pdfua: ProfileResult;
  wcag: WcagResult;
  /** Advice that fails no standard. */
  quality: ProfileResult;
}

export interface ScanReport {
  schemaVersion: string;
  detail: 'compact';
  document: DocumentInfo;
  scan: ScanInfo;
  results: ScanResults;
  issues: Issue[];
}

/** Something that a page paints. */
export interface PageLeaf {
  /** 0 is text, 1 a path, 2 an image, and 3 a shading. */
  k: 0 | 1 | 2 | 3;
  /** Left, bottom, right, and top in points. */
  b: [number, number, number, number];
  /** 1 if it is marked as an artifact. */
  ar: 0 | 1;
  /** Red, green, and blue from 0 to 1. */
  c: [number, number, number];
  /** Text: opacity from 0 to 1. */
  a?: number;
  /** Text: font size in points. */
  fs?: number;
  /** Text: 1 if it is bold. */
  bd?: 0 | 1;
  /** Text: number of characters. */
  len?: number;
  /** Text: 1 if most letters are capitals. */
  up?: 0 | 1;
  /** Text: number of digits. */
  dg?: number;
  /** Text: 1 if it starts with a bullet. */
  bl?: 0 | 1;
  /** Others: 1 if it is stroked. */
  st?: 0 | 1;
  /** Others: 1 if it is filled. */
  fl?: 0 | 1;
}

export interface PageLeaves {
  /** The index of the page. The first one is 0. */
  page: number;
  mediaBox: [number, number, number, number];
  cropBox: [number, number, number, number];
  rotation: 0 | 90 | 180 | 270;
  /** The length of `leaves`, which holds at most 4,096. */
  leafCount: number;
  /** How many more leaves the page has. What is painted last is left out. */
  leavesLeftOut: number;
  leaves: PageLeaf[];
  /** Why parts of the page could not be read. */
  errors?: string[];
}

export interface PageLeavesDocument {
  /** The number of pages of the document, which can be more than those in `pages`. */
  pageCount: number;
  pages: PageLeaves[];
}
