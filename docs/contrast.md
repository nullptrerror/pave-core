# How contrast is measured

`text-contrast` compares the colour of each text on a page with what is painted behind it, as [WCAG 2.2, 1.4.3](https://www.w3.org/TR/WCAG22/#contrast-minimum) defines it. WCAG defines the ratio for colours in sRGB, so other colours are converted first.

## Texts

| Text | How it is measured |
| --- | --- |
| Filled, stroked or both (`Tr` 0, 1, 2, 4, 5, 6) | Each of the two against what is behind the text. The better ratio counts, because an outline alone can make a text readable. |
| Only a clip (`Tr` 7) | What is painted through the letters is their colour. |
| Not visible: `Tr` 3, an opacity of 0, a hidden layer, or a clip through which nothing is painted | Not measured. |
| In a form field or a `FreeText` annotation | The normal appearance (`/AP /N`) is measured like the content of the page, on top of what is painted before it. This includes read-only fields, because people still read them. A field without an appearance, the marks of check boxes and radio buttons, and the text of other annotations are not measured. |
| In an artifact | Too little contrast gives the warning `text-contrast/artifact`, which does not count for WCAG. A footer needs contrast and pure decoration does not, and the file does not say which of them it is. All strings of an artifact are one place in the report. Backgrounds and watermarks that are marked as such are not measured. |

Each letter is measured at nine points in its middle, and the median counts. The letter with the least contrast decides for its string.

Strings beside each other on a line are one place in the report, which quotes their text and gives the least contrast of them. Many programs paint a line in several strings, and browsers often one for each letter. A place ends where the size of the text or its contrast changes (by more than a tenth), at a text that can be read, and at a gap between columns.

## Backgrounds

Everything that the page paints before a text counts: boxes, lines, pictures, gradients and patterns, with their transparency, blend modes and soft masks. Where nothing is painted, the paper is white.

The shapes of other texts are not read. If a text has too little contrast, but lies on a larger glyph with whose colour it has enough, such as a white number on a black circle of a font, it gives `text-contrast/not-checked`.

If the colour of something visible there cannot be found, the text gives `text-contrast/not-checked` instead of a ratio. This happens with damaged or very large pictures, functions, shadings and patterns.

## Large text

WCAG asks for 3:1 instead of 4.5:1 if a text has at least 18 points, or at least 14 points and is bold. Bold means a weight of 700 or more:

- `/FontWeight` is at least 700, or `/Flags` has ForceBold.
- The name of the font has a word such as Bold, ExtraBold, Black or Heavy. SemiBold and Demi stand for 600, so they are not bold.
- The text is filled and stroked in the same colour, with a stroke of at least 2 % of its size. Programs do this if a font has no bold style.

The weight inside an embedded font program is not read.

## Colours

| Colour space | How it is converted |
| --- | --- |
| `DeviceGray`, `DeviceRGB` | Taken as sRGB. |
| `DeviceCMYK` | With a fixed formula that comes close to common printing on coated paper. A page does not say how its CMYK should look, so viewers differ here. |
| `CalGray`, `CalRGB`, `Lab` | With the white point, gamma, matrix and range of the space (ISO 32000-1, 8.6.5). Some viewers ignore the gamma of `CalGray`. |
| `ICCBased` | With the embedded profile (ISO 32000-1, 8.6.5.5), for grey, RGB and CMYK. |
| `Indexed`, `Separation`, `DeviceN` | With their table or function, and then like the space that it leads to. |

JPEG pictures with four components are read as amounts of ink in their colour space, also those with the marker of Adobe programs. Only a `/Decode` array inverts them.

A Rust program can use its own transforms for DeviceCMYK and for ICC profiles (`ScanHooks::colors`). They apply to everything in this document: texts, paths, images, shadings, patterns and soft masks.

About embedded profiles:

- The table for the relative colorimetric intent (`A2B1`) is used, then `A2B0`, and then the curves and the matrix of the profile. A page can name another intent, which is not looked at.
- There is no black point compensation. Some viewers have it, which makes the darkest colours of CMYK a little darker.
- If a profile is damaged, too large ([limits.md](limits.md)) or for another kind of colour, the space in `/Alternate` stands for it, or else the device space with as many components.

## Form fields

`field-outline` looks at the form fields that people can fill in, as [WCAG 2.2, 1.4.11](https://www.w3.org/TR/WCAG22/#non-text-contrast) describes it. A field that can only be recognised by its border or background needs a contrast of 3:1 there. `field-outline/low-contrast` reports fields with less, and gives the ratio.

The colours are compared along three lines across each side of the field, from 10 points outside to its middle, or at most 30 points inside. One side with enough contrast is enough. It can come from the field or from the page, such as a box or a line around it. Anything else that the field paints with enough contrast will do too, such as a dot in its middle.

These fields are not reported:

- fields without a border or background of their own, because the viewer decides how they look
- fields that show a text, are on a text of the page, or are above a line of `_`
- fields that cannot be changed, push buttons, signature fields, and check boxes and radio buttons that are on
- fields without an appearance (`/AP /N`)

## Graphics

The contrast of icons, charts and other graphics is not measured. WCAG 1.4.11 asks for 3:1 only for the parts that are needed to understand a graphic, and no program can tell which ones these are. A person has to check them.

## Links within a text

`link-color` compares the colour of a link with the text next to it, as [WCAG 2.2, 1.4.1](https://www.w3.org/TR/WCAG22/#use-of-color) and [failure F73](https://www.w3.org/WAI/WCAG22/Techniques/failures/F73) describe it. A link that has only another colour needs a contrast of 3:1 to that text, or people who do not see the difference cannot find it. `link-color/similar` reports links with less.

A link is not reported if it has another sign:

- a border that the viewer draws, or a line, a box or a picture that is painted at the link and not at the text next to it
- another font, size or slant
- a text that is a web or e-mail address

Links that these rules cannot be applied to are left out without a finding:

- links without a word next to them in the same line, such as in a menu or a list
- links in a table of contents or an index: by their tags, by a row of dots, or because they are page numbers after a comma at the end of a line
- links in the colour of the text around them, because then the colour does not tell anything
- links whose area has text in several colours, and texts with a pattern, a transparent colour or a colour that cannot be read
- links in artifacts
