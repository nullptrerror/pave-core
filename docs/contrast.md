# How contrast is measured

`text-contrast` compares the colour of each text on a page with what is painted behind it, as [WCAG 2.2, 1.4.3](https://www.w3.org/TR/WCAG22/#contrast-minimum) defines it. WCAG defines the ratio for colours in sRGB, so other colours are converted first.

## Colours

| Colour space | How it is converted |
| --- | --- |
| `DeviceGray`, `DeviceRGB` | Taken as sRGB. |
| `DeviceCMYK` | With a fixed formula that comes close to common printing on coated paper. A page does not say how its CMYK should look, so viewers differ here. |
| `CalGray`, `CalRGB`, `Lab` | With the white point, gamma, matrix and range of the space (ISO 32000-1, 8.6.5). Some viewers ignore the gamma of `CalGray`. |
| `ICCBased` | With the embedded profile (ISO 32000-1, 8.6.5.5), for grey, RGB and CMYK. |
| `Indexed`, `Separation`, `DeviceN` | With their table or function, and then like the space that it leads to. |

About embedded profiles:

- The table for the relative colorimetric intent (`A2B1`) is used, then `A2B0`, and then the curves and the matrix of the profile. A page can name another intent, which is not looked at.
- There is no black point compensation. Some viewers have it, which makes the darkest colours of CMYK a little darker.
- If a profile is damaged, too large ([limits.md](limits.md)) or for another kind of colour, the space in `/Alternate` stands for it, or else the device space with as many components.
