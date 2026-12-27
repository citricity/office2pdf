# Bundled fallback fonts

## Noto Sans 2.015

`NotoSans-Regular.ttf` is the unhinted static Regular face from the official
Noto Sans 2.015 release. It is loaded only when a document requests Aptos, for
the characters that Sartos lacks. LibreOffice 25.2 resolves the unembedded
Aptos footer in the poster fixture from issue #1463 to Noto Sans.
An Aptos face embedded in the package or supplied by the caller still wins.

- Release tag: `NotoSans-v2.015`
- Source commit: `c4a321e123e4d4ff315f57f4e0adf294fe3a95be`
- Release URL: <https://github.com/notofonts/latin-greek-cyrillic/releases/tag/NotoSans-v2.015>
- Release archive SHA-256: `0c34df072a3fa7efbb7cbf34950e1f971a4447cffe365d3a359e2d4089b958f5`
- `NotoSans-Regular.ttf` SHA-256: `f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8`
- License: SIL Open Font License 1.1; see `OFL-1.1.txt`

Reproduce the committed asset from the pinned release archive while keeping
the archive's nested path out of the repository:

```sh
unzip -p NotoSans-v2.015.zip \
  NotoSans/unhinted/ttf/NotoSans-Regular.ttf \
  > crates/office2pdf/fonts/NotoSans-Regular.ttf
printf '%s  %s\n' \
  f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8 \
  crates/office2pdf/fonts/NotoSans-Regular.ttf \
  | shasum -a 256 -c -
```

The final command must report `OK`.

## Selawik 1.01

`Selawik-Regular.ttf` and `Selawik-Bold.ttf` are the `selawk.ttf` and
`selawkb.ttf` faces from Microsoft's official Selawik 1.01 binary release.
Microsoft describes Selawik as its open-source replacement for Segoe UI, and
the two families carry the same glyph advances used by the issue #1472 Gift
Budget workbook. They are loaded only when a document requests Segoe UI, so an
unavailable proprietary face keeps its native spreadsheet indents and wrap
boundaries without changing the fallback book for unrelated conversions.
A presentation also loads them for the fonts PowerPoint prints in Segoe UI, and
for Nirmala UI, whose Latin letters have the same advances. `Selawik-Light.ttf`
is the release's `selawkl.ttf`, for Segoe UI Light and Semilight in a
presentation, and `Selawik-Semibold.ttf` its `selawksb.ttf`, for Segoe UI
Semibold in one. The release's own semilight face states the weight of the light
one, so Typst cannot tell them apart. Where Segoe UI's widths differ, the slides'
layout keeps to Segoe UI's (`o2p-ascii-advances`).

- Release tag: `1.01`
- Source repository: <https://github.com/microsoft/Selawik>
- Release URL: <https://github.com/microsoft/Selawik/releases/tag/1.01>
- Release archive SHA-256: `3f62c51e05e3b5a1e6241cf92a371f0be2ea1183aa87b30718bbd40832a8d423`
- `Selawik-Regular.ttf` SHA-256: `e9d98518d8ac2817782a9a382430463a2e0793ea68350b695bb727d9a830ee1c`
- `Selawik-Bold.ttf` SHA-256: `f0db5e174a90e0956ad7d2844bdca1d5e6da92ec65b2c04e57ba9b180668c904`
- `Selawik-Light.ttf` SHA-256: `8e19d073091a1e869b5b0d48b925e605c0a4c6ece7df7b22a364fb065314c4c5`
- `Selawik-Semibold.ttf` SHA-256: `0a9e9d0549a10f24bef9b3a29e06fe6e0b5c21e7a784c503b048a307841a7783`
- License: SIL Open Font License 1.1 with Reserved Font Name Selawik; see
  `Selawik-LICENSE.txt`
- `Selawik-LICENSE.txt` SHA-256: `77b7c2506d4efb22e09c8ccf10159f4956eab3ef7c007fef95de136bcf45300c`

Reproduce the committed assets from the pinned release archive:

```sh
gh release download 1.01 \
  --repo microsoft/Selawik \
  --pattern Selawik_Release.zip
printf '%s  %s\n' \
  3f62c51e05e3b5a1e6241cf92a371f0be2ea1183aa87b30718bbd40832a8d423 \
  Selawik_Release.zip \
  | shasum -a 256 -c -
unzip -p Selawik_Release.zip selawk.ttf \
  > crates/office2pdf/fonts/Selawik-Regular.ttf
unzip -p Selawik_Release.zip selawkb.ttf \
  > crates/office2pdf/fonts/Selawik-Bold.ttf
unzip -p Selawik_Release.zip selawkl.ttf \
  > crates/office2pdf/fonts/Selawik-Light.ttf
unzip -p Selawik_Release.zip selawksb.ttf \
  > crates/office2pdf/fonts/Selawik-Semibold.ttf
curl -fL \
  https://raw.githubusercontent.com/microsoft/Selawik/1.01/LICENSE.txt \
  -o crates/office2pdf/fonts/Selawik-LICENSE.txt
printf '%s  %s\n' \
  e9d98518d8ac2817782a9a382430463a2e0793ea68350b695bb727d9a830ee1c \
  crates/office2pdf/fonts/Selawik-Regular.ttf \
  f0db5e174a90e0956ad7d2844bdca1d5e6da92ec65b2c04e57ba9b180668c904 \
  crates/office2pdf/fonts/Selawik-Bold.ttf \
  8e19d073091a1e869b5b0d48b925e605c0a4c6ece7df7b22a364fb065314c4c5 \
  crates/office2pdf/fonts/Selawik-Light.ttf \
  0a9e9d0549a10f24bef9b3a29e06fe6e0b5c21e7a784c503b048a307841a7783 \
  crates/office2pdf/fonts/Selawik-Semibold.ttf \
  77b7c2506d4efb22e09c8ccf10159f4956eab3ef7c007fef95de136bcf45300c \
  crates/office2pdf/fonts/Selawik-LICENSE.txt \
  | shasum -a 256 -c -
```

The final two checksum commands must report `OK` for the archive, all faces,
and the license.

## Stand-ins for Tahoma, Verdana and Comic Sans MS

Each pair (Regular and Bold) is loaded only when a document requests the Office
family it stands in for and neither the host, the document nor the caller
supplies that family. All three were kept because they land
Windows Excel sheets closer to Excel's own PDFs than the faces these requests
reached before, on a host without the Office family.

| Office family | Bundled family | Average width against the original, Regular / Bold |
|---|---|---|
| Tahoma | Wine Tahoma | 0.0% / 0.0% |
| Verdana | DejaVu Sans 2.37 | -0.5% / +0.3% |
| Comic Sans MS | Comic Relief | 0.0% / 0.0% |

### Wine Tahoma

`WineTahoma.ttf` and `WineTahoma-Bold.ttf` are Wine's `tahoma.ttf` and
`tahomabd.ttf`, made to Tahoma's widths. They are modified (24 December 2026):
only the family name is changed, from `Tahoma` to `Wine Tahoma`, by
`scripts/rename_font.py`, so they never take the place of a real Tahoma. Their
FontForge sources are `WineTahoma-tahoma.sfd.xz` and
`WineTahoma-tahomabd.sfd.xz`, as Wine ships them.

- Source: <https://github.com/wine-mirror/wine/tree/8233e7e4bd1561efabb57705300cf413f03c2f64/fonts>
- Wine's `tahoma.ttf` SHA-256: `f1e0bfc7e7102145f2416fdc19e375fe61d0038910dcf4e8c07750aaaeb8e801`
- Wine's `tahomabd.ttf` SHA-256: `287d63199b931de89a76ea80551df50f74dba9a9a800034f4eb584887684d272`
- `WineTahoma.ttf` SHA-256: `97e3ae09943b29cfc19f171f2b186a3677e8a37a04e18ccb2a00091eb04c5366`
- `WineTahoma-Bold.ttf` SHA-256: `290b4df7dbb30824d64776c93eab11c8d031858f755fd21f20a300ea47c0d54c`
- License: GNU LGPL 2.1 or later; see `WineTahoma-LICENSE.txt`. Copyright 2004
  Larry Snyder, based on Bitstream Vera Sans, copyright 2003 Bitstream, Inc.

```sh
python3 scripts/rename_font.py tahoma.ttf \
  crates/office2pdf/fonts/WineTahoma.ttf "Wine Tahoma"
python3 scripts/rename_font.py tahomabd.ttf \
  crates/office2pdf/fonts/WineTahoma-Bold.ttf "Wine Tahoma"
```

### Wine Symbol and Wine Wingdings

`WineSymbol.ttf` and `WineWingdings.ttf` are Wine's `symbol.ttf` and
`wingding.ttf`, renamed in the same way (24 December 2026) from `Symbol` and
`Wingdings`. They are for presentations alone, whose bullets name these fonts,
where the host lacks the font or, as with macOS's Symbol, its copy lacks the
glyph. Their character map is stated for Unicode too, as Windows' own fonts
have it, since the converter reads no other. Wine's Symbol has every glyph of the original, at its width. Its
Wingdings has about a hundred, the usual bullets among them, at theirs. Their
FontForge sources are `WineSymbol-symbol.sfd.xz` and
`WineWingdings-wingding.sfd.xz`.

- Source: as for Wine Tahoma
- Wine's `symbol.ttf` SHA-256: `d79da0fbd9a9f3cf806059bb1f2c9d7ce43dd9e3e4c7d4dcc5d9f2759b81196f`
- Wine's `wingding.ttf` SHA-256: `cf5784b53e365ecfad1661b8b23d133effa1d3b54fb7a51137c8a9548f0db08e`
- `WineSymbol.ttf` SHA-256: `14e2743373ff7c4617a5105f96175cccb06c81ddeeb4e9d1bc2fa9bb6b962b7a`
- `WineWingdings.ttf` SHA-256: `061bbcb84c00e90d471e4963be416ef4ca823b375a06b86f5231f92141f7f0e0`
- License: GNU LGPL 2.1 or later; see `WineTahoma-LICENSE.txt`. Copyright 2009
  Jon Parshall for CodeWeavers (Symbol) and 2013 Dmitry Timoshkov (Wingdings).

```sh
python3 scripts/rename_font.py symbol.ttf \
  crates/office2pdf/fonts/WineSymbol.ttf "Wine Symbol"
python3 scripts/rename_font.py wingding.ttf \
  crates/office2pdf/fonts/WineWingdings.ttf "Wine Wingdings"
```

### DejaVu Sans 2.37

`DejaVuSansOffice.ttf` and `DejaVuSansOffice-Bold.ttf` are the official
release's `DejaVuSans.ttf` and `DejaVuSans-Bold.ttf`, modified in two ways: cut
to the characters Verdana has, and renamed to `DejaVu Sans Office`. A bundled
face leads the host's own, so the whole family under its own name would also
take over text in other fonts and scripts.

- Release URL: <https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37>
- `dejavu-fonts-ttf-2.37.zip` SHA-256: `7576310b219e04159d35ff61dd4a4ec4cdba4f35c00e002a136f00e96a908b0a`
- `DejaVuSansOffice.ttf` SHA-256: `c76b8e135e25f3bd4963f459086f970a36f1b3bd1c0460ff311f4301b459ea1a`
- `DejaVuSansOffice-Bold.ttf` SHA-256: `5dd21176ec519dff6a56fde2935309117e5e944669bdf74a1ba63430bcec2d44`
- License: Bitstream Vera and Arev licenses, changes in the public domain; see
  `DejaVu-LICENSE.txt`

Made with HarfBuzz's `hb-subset`; the same for `-Bold`:

```sh
unicodes="0020-007E,00A0-017F,018F-018F,0192-0192,01A0-01A1,01AF-01B0,01FA-01FF,\
0218-021B,0259-0259,02C6-02C7,02C9-02C9,02D8-02DD,0300-0301,0303-0303,\
0309-0309,0323-0323,037E-037E,0384-038A,038C-038C,038E-03A1,03A3-03CE,\
0401-044F,0451-045F,0490-0493,0496-0497,049A-049D,04A2-04A3,04AE-04B3,\
04B8-04BB,04D8-04D9,04E8-04E9,0564-0564,0580-0580,0E3F-0E3F,1E80-1E85,\
1EA0-1EF9,2012-2015,2017-2022,2026-2026,2030-2030,2032-2034,2039-203A,\
203C-203C,203E-203E,2044-2044,2074-2075,2077-2078,207F-207F,20A0-20B5,\
2105-2105,2113-2113,2116-2116,2120-2120,2122-2122,2126-2126,212E-212E,\
215B-215E,2202-2202,2206-2206,220F-220F,2211-2212,2215-2215,2219-221A,\
221E-221E,222B-222B,2248-2248,2260-2261,2264-2265,2500-2500,2502-2502,\
250C-250C,2510-2510,2514-2514,2518-2518,25A1-25A1,25AA-25AB,25CA-25CA,\
25CF-25CF,25E6-25E6,266A-266A,FB01-FB02,FFE5-FFE6,2010-2011,20BF"
hb-subset DejaVuSans.ttf --unicodes="$unicodes" --name-IDs='*' \
  --layout-features=kern,mark,mkmk,ccmp,liga,locl -o subset.ttf
python3 scripts/rename_font.py subset.ttf \
  crates/office2pdf/fonts/DejaVuSansOffice.ttf "DejaVu Sans Office"
```

### Comic Relief

`ComicRelief-Regular.ttf` and `ComicRelief-Bold.ttf`, unmodified from Google
Fonts.

- Source: <https://github.com/google/fonts/tree/0ed65319a02d76e729fbf45ff65349915a26b15e/ofl/comicrelief>
- `ComicRelief-Regular.ttf` SHA-256: `9ef4958ab06385d91f635f83a15569786b243f9d010cfb3f9a5cdda593c7bc22`
- `ComicRelief-Bold.ttf` SHA-256: `33aee007212b696afd57d50c901135cd723cd188f7ad98f3a1c572ea64e8f0d5`
- License: SIL Open Font License 1.1; see `ComicRelief-LICENSE.txt`

## Sartos, Sarchet, Sartury Emo, Sarero Black, Sarlite, Sarmond, Sarklin, Sarcida, Sarbria, Sarsolas, Sarvrit and others 0.1

These are made here, by `scripts/build_sartos.py`, each to stand in for one
Office font:

| Bundled | Stands in for | Made from | Characters |
| --- | --- | --- | --- |
| Sartos | Aptos | Noto Sans | 989 |
| Sartos Narrow | Aptos Narrow | Noto Sans | 743 |
| Sarchet | Trebuchet MS | Noto Sans | 556 |
| Sartury Emo | Century Gothic | Outfit | 328 |
| Sarero Black | Arial Black | Archivo | 418 |
| Sarlite | Calibri Light | Carlito | 1544 |
| Sarmond | Garamond | EB Garamond | 661 |
| Sarklin | Franklin Gothic Medium | Libre Franklin | 491 |
| Sarcida | Lucida Sans Unicode | Noto Sans | 996 |
| Sarbria | Cambria | Noto Serif | 733 |
| Sarbria Math | Cambria Math | STIX Two Math | 2161 |
| Sarsolas | Consolas | Noto Sans Mono | 746 |
| Sarorgia | Georgia | Gelasio | 509 |
| Sarrow | Arial Narrow | Arimo | 563 |
| Sarqua | Book Antiqua | Libertinus Serif | 547 |
| Sarlatino | Palatino Linotype | Libertinus Serif | 674 |
| Sarokman | Bookman Old Style | Besley | 372 |
| Sarstantia | Constantia | Newsreader | 454 |
| Sarndara | Candara | Source Sans 3 | 668 |
| Sarbel | Corbel | Commissioner | 650 |
| Sargoe | Segoe UI | Selawik | 332 |
| Sarentury | Century | Besley | 372 |
| Sarsans | Microsoft Sans Serif | Arimo | 726 |
| Sarpact | Impact | Anton | 393 |
| Sarschweiler | Haettenschweiler | Anton | 239 |
| Sarvrit | Arial's Hebrew | Open Sans | 58 |
| Sarvrit Text | Calibri's Hebrew | Open Sans | 58 |
| Sarvrit Serif | Times New Roman's Hebrew | Frank Ruhl Libre | 79 |

Each letter is the free font's own, scaled to the Office font's x-height and
cap height, taken from the free font's width axis (or widened or
narrowed, where the font has none) and spaced so that its advance is the Office
font's, to the unit. Of the Office font only those numbers and its line metrics are used; no
outline or other table is. Sartos Narrow is scaled to the x-height
alone. A character that a stand-in lacks comes from the next font in the chain.
Sarbria Math is STIX Two Math 3% larger, with only what equations
hold and no letter spaced anew.
Carlito has no light weight, so Sarlite's outlines are drawn in by 14
thousandths of an em. It has Carlito's kerning, which is made to follow
Calibri's, and Sarbria has Caladea's, which is made to follow Cambria's. Sartos,
Sarchet, Sarero Black, Sarmond and Sarklin have the kerning that PowerPoint was
seen to print each pair of letters with, measured in PDFs of a deck of all
pairs; Sartos Bold has that of Sartos Regular. So do Sarrow, Sarlatino, Sarstantia,
Sarndara, Sarbel, Sargoe, Sarentury and Sarpact. The others have none, and
PowerPoint was seen to kern no pair of Georgia, Book Antiqua, Bookman Old Style,
Haettenschweiler and Microsoft Sans Serif. The Hebrew letters are widened or narrowed to the original's
advance.

Slides kern this text, and Word kerns it where a document asks for it. Excel
kerns no cell, header or footer, as its PDF of a sheet in six fonts showed, so
those state `kerning: false` whatever pairs a stand-in has.

Those from Sarlite on are for presentations alone, where the host lacks the Office
font: a Word document and a sheet keep the fonts they had. Each prints decks
closer to PowerPoint's own PDFs than the font it takes over from.

Sarchet, Sartury Emo and Sarero Black are painted only where the host has not
the Office font. Sartos and Sartos Narrow are painted also where it has: a
host's own Aptos is not used, so that output does not depend on the host
(issue #1463). A copy the document embeds or the caller supplies always wins.

Sarbria, Sarorgia, Sarrow, Sarqua, Sarlatino, Sarokman, Sarstantia, Sarndara and
Sarbel have an italic; other italic text is slanted by the converter. Sarero Black,
Sarlite, Sarklin, Sarcida, Sarentury, Sarsans, Sarpact and Sarschweiler have one
weight, as their originals do.

- `Sartos-Regular.ttf` SHA-256: `101c4ab107d9eb2f5b92c2b79180289723506294955fb5bc6882c0510e0bb939`
- `Sartos-Bold.ttf` SHA-256: `cee489e208c28629e5a4503bd3924d7bca26918fab8225aedfd8d37fe70bef4e`
- `SartosNarrow-Regular.ttf` SHA-256: `4261cbfa868daa90d298a96b4af96107eaa373525ed053105ad63aea727f68ee`
- `SartosNarrow-Bold.ttf` SHA-256: `028e0e617c74dd9374578a87e9375c245ab98de80ef509e5825cc808b0216687`
- `Sarchet-Regular.ttf` SHA-256: `c42d601a8bbb075c31c7d2046aff36dcef5c6fbe2a512e64b8e027ca6fc27f30`
- `Sarchet-Bold.ttf` SHA-256: `9c4134ebaf5361431aeacbe2287a7489ea4ec0f624da71d7c0c5d794e99079ff`
- `SarturyEmo-Regular.ttf` SHA-256: `ec185202c36724952188cb4986adc6b27af27e02dcaaf0c93b0a796fcdde1fdf`
- `SarturyEmo-Bold.ttf` SHA-256: `7afcb04ebd9b627a4e2602ea7547e1e85a54c6af94e37dbe2bed81049e0b52cb`
- `SareroBlack-Regular.ttf` SHA-256: `10d0b1c6b06c05c92a47355bcab7b2826890204143feb7fead30f8a5201c2aa9`
- `Sarlite-Regular.ttf` SHA-256: `66fdfe1dd117cd566296936cd1c932041ebbd20ad39c7f615f629941cd9ab551`
- `Sarmond-Regular.ttf` SHA-256: `4caf0aad23357f605bab948dbd36e14d4eb9149c8daa517ee71fb00857929b22`
- `Sarmond-Bold.ttf` SHA-256: `7c62d3fdefaadc8e6253dce1816f8d8bdef45fa283148044e48ae2450790b244`
- `Sarklin-Regular.ttf` SHA-256: `db6835d729673633c92ef591dcda886b9e10757d33d766f3ae1de0c202d2544f`
- `Sarcida-Regular.ttf` SHA-256: `2780fdfc572cc1521d5e851d2363327e795e09d8e8c4fb821fb23ec37c04026a`
- `Sarbria-Regular.ttf` SHA-256: `b1deeb6e8e4ab993e27e0dc0c61af28e97f29ab40195647ec823fe298c4667c7`
- `Sarbria-Bold.ttf` SHA-256: `42c655874624406a4103609eb06d4faee792722941c6e70ab960986408e327ef`
- `Sarbria-Italic.ttf` SHA-256: `598bafe8eb8062d5dfd518ff1f51f109060c68d3f7a99404ae1c0ca4e1865aa0`
- `Sarbria-BoldItalic.ttf` SHA-256: `75472cefff88f5c360c650142e6373133681f976bf97382287a49c96bd5b8f4c`
- `SarbriaMath-Regular.ttf` SHA-256: `449b0d117de8c6540a7f170a5d06f3468a1b485d9a4e8a7a1a849b6587da1e25`
- `Sarsolas-Regular.ttf` SHA-256: `7cb250ce1fec896cc82ec59023cc2b633c673ce35cde72bcfef0961f28339aa2`
- `Sarsolas-Bold.ttf` SHA-256: `7fc6948f0bea0001651afe5d5c6aeceea017562898ebe4abb8964543bb9285f2`
- `Sarorgia-Regular.ttf` SHA-256: `a40bb8b554a10bf74238103243e8c1dd138c0c340060228f8f954baa1e0a97fa`
- `Sarorgia-Bold.ttf` SHA-256: `ae03b15c0e263d31c73bba514e70b5788588f83f859e0f2054df22bcb4a0c38e`
- `Sarorgia-Italic.ttf` SHA-256: `24ad06f28c4f85eec65727f70ca6736299f1283f271cd43d6952d30ce2489114`
- `Sarorgia-BoldItalic.ttf` SHA-256: `16596f16240a3b7d137a2d047435559823bfd24a5108a79bb0486f2f93758ca5`
- `Sarrow-Regular.ttf` SHA-256: `55e33a7dfab92ce5696fe1e53499a160450994d3f158e9e813f594363b81d64f`
- `Sarrow-Bold.ttf` SHA-256: `eda1fafe980fb84de744415754eddf375c06f898a6ec2f0e1c2350c3d2fac86e`
- `Sarrow-Italic.ttf` SHA-256: `540ca8da608dcec153298f7b06cd8acb15dfd7cb11ef6bd5d07edc419b224325`
- `Sarrow-BoldItalic.ttf` SHA-256: `0f1799c149b99487d1836409c1719793ce54213c6c3ba5f39e9902999c5e6feb`
- `Sarqua-Regular.ttf` SHA-256: `856a7111e68f85f9185f76c45945636357f56ea3df9e793b0792f13000cab31d`
- `Sarqua-Bold.ttf` SHA-256: `6b4749b53813fd62cb8a7580b1ceae7093a2ec576d4d2dbed65b4bd5bb1d85ca`
- `Sarqua-Italic.ttf` SHA-256: `2853e610711adb35f92fdc2d94b12e89ec8b5f4516fbceb39d726f291bb458a4`
- `Sarqua-BoldItalic.ttf` SHA-256: `ecb48f70473c0ab974fc634e3158240a299156f922d0d82bf644386746ce0e8d`
- `Sarlatino-Regular.ttf` SHA-256: `c0a2e32f0f4161e44243e97937fe9fef7fb326fe5d14a414a4bcdd69ae488173`
- `Sarlatino-Bold.ttf` SHA-256: `adfac46f57e5012f1be003f51fa7cbf9074fd92a7a1bef937f5cdbe01b0e1206`
- `Sarlatino-Italic.ttf` SHA-256: `84c010a815c5f46e97851a84fca2b4d21390847636b8244560e5187639d177a9`
- `Sarlatino-BoldItalic.ttf` SHA-256: `356f572f132109a6837cb877531bcfbe377c607506bb8a6ac094d51a1dc7ccb9`
- `Sarokman-Regular.ttf` SHA-256: `e582d2d7e91014eca9aa51b91baf7871cf248b4f2b5c17d5f6ad64d66ef1bd69`
- `Sarokman-Bold.ttf` SHA-256: `d468919a092f9b880646a7feb2984d5564ee83b1778912217c2da652ab34474a`
- `Sarokman-Italic.ttf` SHA-256: `02bf18b6bf68bd7a916a2d4ac2eae7d313eaaadaaded70c8601e0f8f3ff577a2`
- `Sarokman-BoldItalic.ttf` SHA-256: `ee4b016b1476c8fece7dc51d71eb7d0cc3c5f25fa13e294c77eae067e9f49fb4`
- `Sarstantia-Regular.ttf` SHA-256: `1bbcebd15d647d956f1f7e8c555595457ee94010ff05674b86631411d46bb93d`
- `Sarstantia-Bold.ttf` SHA-256: `efbb60d69257c27236cec2f6e078617331318f0a80d6c68390b6d9427b2fe63b`
- `Sarstantia-Italic.ttf` SHA-256: `6e31b82f9df62bfbca2f9015620404888d6a0ba40797fb58a9c01115917ea0f7`
- `Sarstantia-BoldItalic.ttf` SHA-256: `834b2274b3305d8ec4202ab2088b26d4bb4c2abfba566ac17edb3952de3a2763`
- `Sarndara-Regular.ttf` SHA-256: `86c88b74507b05edda36db69db0937c9fd1c8fc772e73b9b435cb3bed35c6d2d`
- `Sarndara-Bold.ttf` SHA-256: `9d4f69dcc829b35720178c7a7f8b25d08d62c1fb075a7b6b258530d1d41114f3`
- `Sarndara-Italic.ttf` SHA-256: `7591527160aa3aa044bba378edf8fd6ca6bfd731442367cb57bf570d039fff16`
- `Sarndara-BoldItalic.ttf` SHA-256: `c99d3142e70b65d3a44d48688f8bf386d736944bb3fd2c1b486081f9f1773ddd`
- `Sarbel-Regular.ttf` SHA-256: `d5851c3cc6b765cfc0609c3947be6b04c5455552701a1b19205447a5e5c2212a`
- `Sarbel-Bold.ttf` SHA-256: `cec2b6697f6cd329bfed5daf29633f120c68bab2f5f26fc6f761f1117a573c8a`
- `Sarbel-Italic.ttf` SHA-256: `e1be2335ae0e1194a3a202d0e938422c9352b530106bbddf26e0f7364fdefc95`
- `Sarbel-BoldItalic.ttf` SHA-256: `cea3636488c8cf54bd94fefab55de02d1cee8bfba0a309d0e5ff46da5080d617`
- `Sargoe-Regular.ttf` SHA-256: `1802c23e2a05151b50561df33b5925030adbc1ff0eb81a806de41b4dd9954896`
- `Sargoe-Bold.ttf` SHA-256: `d7ff77281b9794ff2185a024303ff3928d7dbf310eb1717b37f6381c08f17323`
- `Sarentury-Regular.ttf` SHA-256: `d5f4cea90155fac2e2f250960c56f35c8d02603d856f3c2d52c2c02c63cfb3f6`
- `Sarsans-Regular.ttf` SHA-256: `b6cfaa7cda04cc8404cc7a17966d8eef3c9da4fd7f68079ad3e8f79622ef7ede`
- `Sarpact-Regular.ttf` SHA-256: `db5d7cd7ee6b834809378c0299785b7e52f97791bf7f4f78ff0a01a3e94e1669`
- `Sarschweiler-Regular.ttf` SHA-256: `40d88c9ca294043b300eedbb458d8d9cef3f33ced3dba9f4f131533bcbdc27c9`
- `Sarvrit-Regular.ttf` SHA-256: `ff62527d28c4ea713d7528abfd28f2627f7baf0ad56adcb5d6b36f37fc7d91a0`
- `Sarvrit-Bold.ttf` SHA-256: `e7452c373010ba093012f5ea847f2e431490dfb1846eab5fcba4c251ed9e92ad`
- `SarvritText-Regular.ttf` SHA-256: `c58b2ee58be82a412be82105c5e554fe7a56e37eee7543f96d08a4d6e41df3c4`
- `SarvritText-Bold.ttf` SHA-256: `ae5374b59c624e577c5551ace208c80032e13b4f0b7ccf71ab77303c19fe3941`
- `SarvritSerif-Regular.ttf` SHA-256: `447817b201daf58ae24d077c7147b72705436c758ac1904df517cc11724f0baa`
- `SarvritSerif-Bold.ttf` SHA-256: `8060eb9a85294d71a24037056a07782f62d54e086968e4dbd251ddcc6f3b0acf`
- License: SIL Open Font License 1.1; see `SartosNarrow-LICENSE.txt` (Sartos,
  Sartos Narrow, Sarchet and Sarcida), `SarturyEmo-LICENSE.txt`,
  `SareroBlack-LICENSE.txt`, `Sarlite-LICENSE.txt`, `Sarmond-LICENSE.txt`,
  `Sarklin-LICENSE.txt`, `Sarbria-LICENSE.txt`, `SarbriaMath-LICENSE.txt`, `Sarsolas-LICENSE.txt`,
  `Sarorgia-LICENSE.txt`, `Sarrow-LICENSE.txt` (also Sarsans),
  `Sarqua-LICENSE.txt` (also Sarlatino), `Sarokman-LICENSE.txt` (also
  Sarentury), `Sarstantia-LICENSE.txt`, `Sarndara-LICENSE.txt`,
  `Sarbel-LICENSE.txt`, `Sargoe-LICENSE.txt`, `Sarpact-LICENSE.txt` (also
  Sarschweiler),
  `Sarvrit-LICENSE.txt` (also Sarvrit Text) and `SarvritSerif-LICENSE.txt`

Rebuild with HarfBuzz 15.0.0's `hb-subset` and `hb-shape` and these files in one folder:

- `NotoSans[wdth,wght].ttf` from <https://github.com/google/fonts/tree/2984c575fdce412ee02b2baaba67672b9a9434d8/ofl/notosans>,
  SHA-256 `bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d`
- `Outfit[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/outfit>,
  SHA-256 `fc7287273e66929776e2ba54f144fe699080bec29f61bf649d70d871468aeade`
- `Archivo[wdth,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/archivo>,
  SHA-256 `0e094a7d3c7c4c25cf1310c4b30014f1dae9332220b1c2c88f4fa996f0b05053`
- `Carlito-Regular.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/carlito>,
  SHA-256 `f6418f708baede9789daef5d458c0f53d2a888af9820e8062934e504fedc6595`
- `EBGaramond[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/ebgaramond>,
  SHA-256 `ef9512f92f6d579e5dc75af59a5a4b1b8b47d2eda89e00b954d44520e5369027`
- `LibreFranklin[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/librefranklin>,
  SHA-256 `2329f394b10ed1c71107df20fddc11e2bb1b68c1ecbb385f975b36fd64a971f8`
- `NotoSerif[wdth,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/notoserif>,
  SHA-256 `4d8e6761424656867019081a1a01336f3cb086982682698714054fc33f782713`
- `NotoSerif-Italic[wdth,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/notoserif>,
  SHA-256 `e87acbc6c0efd0d9a20d6a8cbbda2b266c14be3a3a6f5af8ec9d7b2460570ad1`
- `NotoSansMono[wdth,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/notosansmono>,
  SHA-256 `2cb2adb378a8f574213e23df697050b83c54c27df465a2015552740b2769a081`
- `OpenSans[wdth,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/opensans>,
  SHA-256 `36643644f318a812aab2d2ed3bb98f8cf0872527f835fe9398d95fe6b9adb878`
- `FrankRuhlLibre[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/frankruhllibre>,
  SHA-256 `f9bf26966681037aae894b031bd0dcf2c1bfdfa128dd0640cf276fe62a338a43`
- `Caladea-Regular.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/caladea>,
  SHA-256 `f1e899278b7b4491aba5b6a8253c4b04c050cc59b21865be5c37559a775153cd`
- `Caladea-Bold.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/caladea>,
  SHA-256 `ae3cb2dcbc925809dd29d2a44e9802211cab66be541bacbfc9c08c74b27c3742`
- `Caladea-Italic.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/caladea>,
  SHA-256 `4359a8e24f748b6447b1ff6d7a174febe70961d29f8bb8634b56dacd740a3deb`
- `Caladea-BoldItalic.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/caladea>,
  SHA-256 `ccabaa7b7e2fdf253d2b1a5fa699dd8a3df8d835a9eb285ad82631a677eb76c0`
- `Gelasio[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/gelasio>,
  SHA-256 `4daecea457258c9ebeb8bc99ed3fd24353618bfad3ea4b93fa0b5d0468fc04e4`
- `Gelasio-Italic[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/gelasio>,
  SHA-256 `52559e845a4d33514e5f93bb9ae7dbeae1894a53f2c565a15f18af40cd337c09`
- `Arimo[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/arimo>,
  SHA-256 `e43898b143ec826ac8cb4034816458a7047fbe0836558de2a1f8c6223ae3e0ca`
- `Arimo-Italic[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/arimo>,
  SHA-256 `a80fc54fd0233c1dfe298577c4d00f5ae81d5bb83510975e473c47e699b7f4ed`
- `LibertinusSerif-Regular.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/libertinusserif>,
  SHA-256 `81ea17858245163742c9f5ddf19e9c54667ee5e026708556fb1bf5dce7f92fae`
- `LibertinusSerif-Bold.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/libertinusserif>,
  SHA-256 `dc5c00822f0d248256dbbe9fea8e68153e90c0dd7f95c906ed667b2ce053b415`
- `LibertinusSerif-Italic.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/libertinusserif>,
  SHA-256 `c8d62202ff921968c491bbbd05f9794213e98e1317c8cbf5edc1d8043f4a21d6`
- `LibertinusSerif-BoldItalic.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/libertinusserif>,
  SHA-256 `8d7406b1e84e4ee1a658289139d16de75ee4380a2309dce2e4d68704b1d8cfe8`
- `Besley[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/besley>,
  SHA-256 `71f352d8859c787631a0978161d48497a72caa69dcae6996d6712a564df86c1e`
- `Besley-Italic[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/besley>,
  SHA-256 `de502a1ab6b06a63982dce8c9e58b3eee8aada175e78d5a4dc0a7b3721f26562`
- `Newsreader[opsz,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/newsreader>,
  SHA-256 `8a08d13f8a6c0d51be379a60af84f945f65369a67e509ee3c3bdcc421254d7c1`
- `Newsreader-Italic[opsz,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/newsreader>,
  SHA-256 `796668611f80b64d5adf182fde3b6f29ed83b4e7cbec7b96937e84ac01364792`
- `SourceSans3[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/sourcesans3>,
  SHA-256 `042fe2cc0b933e328410d7acbd0aa6a1873dca5aef81875f4bc214b08825c7b9`
- `SourceSans3-Italic[wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/sourcesans3>,
  SHA-256 `39e3ab05ccd7cb94907c31005bb5bec1d5432f0b096a2b782976e217a540eb6c`
- `Commissioner[FLAR,VOLM,slnt,wght].ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/commissioner>,
  SHA-256 `866b403dd8ab4168858e1e8fca6485eea5c3ea7b99f7342039d083f28d561912`
- `Anton-Regular.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/anton>,
  SHA-256 `a4ba3a92350ebb031da0cb47630ac49eb265082ca1bc0450442f4a83ab947cab`
- `STIXTwoMath-Regular.ttf` from <https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/stixtwomath>,
  SHA-256 `562551b15b836e6e01d1b7350909baf3c8c8d83260c1190fbf4544333e6936de`
- `Selawik-Regular.ttf` and `Selawik-Bold.ttf` of this folder

```sh
python3 scripts/build_sartos.py SOURCE_DIR crates/office2pdf/fonts
```

## Noto Serif 2.015

`NotoSerif-Regular.ttf` and `NotoSerif-Bold.ttf` are the unhinted static
Regular and Bold faces from the official Noto Serif 2.015 release. They are
loaded only when a document requests `Avenir Next LT Pro`, `Avenir Next W1G
Medium`, or `The Hand Black`. LibreOffice 25.2 resolves those unembedded faces
to Noto Serif in the poster fixture from issue #1458; shipping the same pinned
faces keeps glyph widths and line advance independent of fonts installed on the
host.

- Release tag: `NotoSerif-v2.015`
- Source commit: `c4a321e123e4d4ff315f57f4e0adf294fe3a95be`
- Release URL: <https://github.com/notofonts/latin-greek-cyrillic/releases/tag/NotoSerif-v2.015>
- Release archive SHA-256: `0e9a43c8a4b94ac76f55069ed1d7385bbcaf6b99527a94deb5619e032b7e76c1`
- `NotoSerif-Regular.ttf` SHA-256: `a15cfbbc1539d707115111d672d590a3d70d4f74b4c0a315956da20ae19a14e1`
- `NotoSerif-Bold.ttf` SHA-256: `24ad531e6b05ddad8c3d89572d2c93eb86a6b74e652ce7ee3c3e171de68e84c3`
- License: SIL Open Font License 1.1; see `OFL-1.1.txt`

Reproduce the committed assets from the pinned release archive while keeping
the archive's nested paths out of the repository:

```sh
unzip -p NotoSerif-v2.015.zip \
  NotoSerif/unhinted/ttf/NotoSerif-Regular.ttf \
  > crates/office2pdf/fonts/NotoSerif-Regular.ttf
unzip -p NotoSerif-v2.015.zip \
  NotoSerif/unhinted/ttf/NotoSerif-Bold.ttf \
  > crates/office2pdf/fonts/NotoSerif-Bold.ttf
printf '%s  %s\n' \
  a15cfbbc1539d707115111d672d590a3d70d4f74b4c0a315956da20ae19a14e1 \
  crates/office2pdf/fonts/NotoSerif-Regular.ttf \
  24ad531e6b05ddad8c3d89572d2c93eb86a6b74e652ce7ee3c3e171de68e84c3 \
  crates/office2pdf/fonts/NotoSerif-Bold.ttf \
  | shasum -a 256 -c -
```

The final command must report `OK` for both files.

## Feature-gated WASM Chinese font

`NotoSansCJKsc-GB2312.otf` is included in compiled output only when both the
`wasm32` target and the `wasm-cjk-font` feature are active. It is a Regular
subset of `NotoSansCJKsc-Regular.otf` from the official Noto CJK repository.

- Source commit: `f8d157532fbfaeda587e826d4cd5b21a49186f7c`
- Source URL: <https://github.com/notofonts/noto-cjk/blob/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf>
- Source SHA-256: `2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b`
- Subset SHA-256: `55b8b0257bf8ab3bff637b4150840e898d562099c881e68edce52ba0c1c1f43e`
- Subset size: 3,511,684 bytes
- License: SIL Open Font License 1.1; see `OFL-1.1.txt`

The subset contains printable ASCII and every Unicode character decoded from
valid two-byte GB2312 sequences: 7,540 codepoints total, of which 7,445 are in
GB2312 and 6,763 are Han characters. This is Simplified Chinese coverage, not a
claim of full Traditional Chinese, Japanese, or Korean support.

Rebuild with FontTools 4.63.0 after downloading the pinned source face:

```sh
uv run --with fonttools==4.63.0 python scripts/build_wasm_cjk_font.py \
  /path/to/NotoSansCJKsc-Regular.otf \
  crates/office2pdf/fonts/NotoSansCJKsc-GB2312.otf
```
