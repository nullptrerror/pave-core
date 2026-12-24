# Limits

A small PDF can ask for any amount of work and memory. So that a scan always ends, `pave-core` stops at the limits below. Real files hardly reach them: they were set with the largest of about 12,000 public files in mind.

## When something is not checked

If a limit or damage in the file stops a check, the report has a finding with the status `not-checked`. The file then does not pass the standards that the check belongs to, `scan.engineCompleted` is `false`, and `--check` gives the exit code 2 for these standards.

| Finding | Standards | When |
| --- | --- | --- |
| `page-tree/not-checked` | all | The page tree is more than 256 levels deep or has more than twice as many entries as the file has objects. Also if pages cannot be found. |
| `page-content/not-checked` | all | The content of a page is over one of the limits below. Also if it is damaged. |
| `structure-tree/not-checked` | all | Structure elements are nested more than 256 levels deep. Also if elements share lists of kids, once 1,000,000 of their entries were read again. |
| `annotations/not-checked` | all | Pages share lists of annotations, and 1,000,000 of their entries were read again. The other pages with these lists are not checked for annotations. |
| `header-cells/not-checked` | WCAG, PDF/UA-2 | A table has more than 1,000 columns and header cells that do not say what they apply to. |
| `font-program/not-checked` | PDF/UA | A font program has more than 64 MiB, or all of them together more than 512 MiB. Also if a font program cannot be read. |
| `printer-mark/not-checked` | PDF/UA-1 | What a printer's mark paints cannot be read, or the marks of the file together have more than 32 MiB of content. |
| `text-contrast/not-checked` | WCAG | What is painted behind the text of a page takes too much work, or an image there has more than 16,777,216 pixels or 128 MiB. Also if that image, another part of the background, the colour of the text or the appearance of an annotation cannot be read. The samples of a colour function are not read over 64 MiB, or over 256 MiB for all functions of the file. A shading made of triangles or patches is not read over 6 MiB, or if it has more than 1,048,576 numbers. Text in artifacts is left out without this finding. If the pages before took all the work that there is, the text of a page is not checked at all. |
| `field-outline/not-checked` | WCAG | The same limits stopped the check of what is painted around a form field. |

Limits for the content of a page:

| What | Limit |
| --- | --- |
| Decoded content streams, with the forms that the page draws | 256 MiB |
| Operations | 20,000,000 |
| Values that one operation has, with those in its arrays and dictionaries | 1,000,000 |
| Forms inside each other | 64 levels |
| Saved graphics states (`q`) or marked-content sequences inside each other | 4,096 levels |
| Filters of one stream | 16 |
| Memory for what the page paints (estimate) | 512 MiB |
| Memory for what all pages paint (estimate) | 1.5 GiB |
| Work for the content of all pages | 1,073,741,824 units, and 64 more for each byte of the content streams in the file |

A decoded byte is one unit of work. An operation is 32, and so is each of its values, apart from those of operations that only have numbers. Operations that take longer count for more. All pages share this limit, because a small file can use the same content on thousands of pages. The pages after the one that reaches it are not checked.

Limits for what is painted behind texts and form fields:

| What | Limit |
| --- | --- |
| Steps for one page | 1,073,741,824 |
| Steps for all pages | 2,147,483,648, and 256 more for each byte of the streams in the file |
| Memory for the images, patterns and masks of the pages that are checked at the same time (estimate) | 1 GiB |

A step takes about 4 ns. The limit for the memory changes no result: pages wait until there is room for them, and one page alone may take more.

## What a report lists

A finding lists at most 10,000 places without a position for each page, and all findings together list at most 1,000,000 places. Of line art that is neither tagged nor an artifact, a report lists at most 1,000 places for each page. `occurrenceCount` and `pages` still count all of them.

The place of a structure element that is on several pages has its box on at most 100 of the other pages (`element.otherPages`), and all places together have at most 100,000 of these boxes. `element.pageCount` still counts all pages.

A place of a JPEG picture can have a preview (`snippet.imageData`). A picture has it only at the first of its places, and all previews together have at most 12 MiB of image data. Pictures for which there is no room have none.

## What is read only in part

These limits do not show in the report. Files that reach them are rare.

| What | Limit |
| --- | --- |
| Text strings, such as alternative texts and titles | 4,096 bytes, after up to 64 KiB of white space |
| Name of a structure type | 512 bytes |
| Attribute objects or classes of one structure element | 256 |
| Areas of a link (`/QuadPoints`) | 1,000 |
| Entries of all `/RoleMapNS` dictionaries together | 100,000 |
| Entries of a `/Differences` array | 1,024 |
| An ICC profile | 16 MiB, and 16 times the length of its stream if it has more than 4 KiB. The space in `/Alternate` or a device space stands for a larger one. |
| Comparison of the links of one page with the text around them | 500,000 characters in the lines of the links, and 20,000,000 comparisons |
| A CMap | 8 MiB and 256 code space ranges |
| Objects of a file whose cross-reference table has to be rebuilt | 1,000,000 |
