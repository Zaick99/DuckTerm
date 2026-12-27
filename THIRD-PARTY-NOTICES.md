# Third-party notices

DuckTerm is a rewrite in Rust of the ideas of [Tabby](https://github.com/Eugeny/tabby)
and ships its colour schemes, converted to one line each (`src/schemes.txt`).
Tabby is distributed under this licence:

    The MIT License (MIT)
    
    Copyright (c) 2017 Tabby Developers
    
    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:
    
    The above copyright notice and this permission notice shall be included in
    all copies or substantial portions of the Software.
    
    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
    THE SOFTWARE.

The executables also contain the Rust crates listed in `Cargo.lock`, each under its own
licence (mostly MIT or Apache-2.0), and the fonts bundled with `epaint_default_fonts`:
Ubuntu (Ubuntu Font Licence), Hack (MIT and Bitstream Vera), Noto Emoji (SIL OFL 1.1) and
emoji-icon-font (MIT).

The fonts in `assets/fonts` are built into the executables, each with its licence next to it: Special
Gothic (Copyright 2023 The Special Gothic Project Authors) and Martian Mono (Copyright 2021 The
Martian Mono Project Authors), reduced to one width, and Archivo Black
(Copyright 2017 The Archivo Black Project Authors), reduced to the letters of the name, under the SIL Open Font License 1.1; Symbols Nerd Font
(Copyright (c) 2014 Ryan L McIntyre) under the MIT licence.

The icons for tabs (`assets/icons.png`) are credited one by one in
[`assets/icons-credits.md`](assets/icons-credits.md). Devicon uses the MIT licence whose text is
above, Copyright (c) 2015 konpa. Dashboard Icons (Copyright (c) 2024 Bjorn Lammers, Meier Lukas,
Thomas Camlong and Homarr Labs) uses the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0);
its drawings are rasterised, some reduced to one colour. Lucide uses this one:

    ISC License

    Copyright (c) Lucide Icons and Contributors

    Permission to use, copy, modify, and/or distribute this software for any
    purpose with or without fee is hereby granted, provided that the above
    copyright notice and this permission notice appear in all copies.

    THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
    WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
    MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
    ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
    WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
    ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
    OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
