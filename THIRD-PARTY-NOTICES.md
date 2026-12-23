# Third-party notices

What other people wrote that stands in this repository, or that code here was
written from. The rest of the repository is under the Apache License 2.0
([LICENSE](LICENSE)).

This list does not name the packages that Cargo, SwiftPM, pip and opam fetch at
build time. They are not copied here; each carries its own licence.

## Bootstrap 5.3.3

`jas_dioxus/assets/vendor/bootstrap-5.3.3.min.css` is a copy of the stylesheet
of [Bootstrap](https://getbootstrap.com/), unchanged. MIT licence,
Copyright (c) 2011-2024 The Bootstrap Authors. The text of the licence is below.

## geo-booleanop

The sweep of the Boolean operations follows F. Martínez, A. J. Rueda and
F. R. Feito, "A new algorithm for computing Boolean operations on polygons"
(2009). Its first version here drew on
[rust-geo-booleanop](https://github.com/21re/rust-geo-booleanop), a Rust port:
the case of two edges on one line was written from it. That function is no
longer in the Rust app. It stands in the frozen OCaml port, as
`handle_collinear` in `jas_ocaml/lib/algorithms/boolean.ml`. MIT licence,
Copyright (c) 2018 Alexander Milevski. The text of the licence is below.

## FitCurves.c

The curve fitter (`jas_dioxus/src/algorithms/fit_curve.rs`, and its twins in the
other ports) was written from Philip J. Schneider's program for "An Algorithm for
Automatically Fitting Digitized Curves" (Graphics Gems, 1990), which stands in
[GraphicsGems](https://github.com/erich666/GraphicsGems) as `FitCurves.c`. Its
licence allows any use and asks for no credit.

## TeX's hyphenation patterns

The short list of English patterns in the hyphenators
(`EN_US_PATTERNS_SAMPLE` in `jas_dioxus/src/algorithms/hyphenator.rs`, and its
twins in the other ports) is written in the form of the patterns that Frank
Liang made for TeX; 22 of its 103 different patterns are also in `hyphen.tex`.

## The MIT licence

The text is the same for Bootstrap and geo-booleanop, each under its own
copyright line.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
