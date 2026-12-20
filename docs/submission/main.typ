#import "template.typ": *
#show: report
#label("AQA   /   A-level Computer Science")
#v(5pt)
#rule
#v(1fr)
#align(center)[
  #text(size: 88pt, weight: "bold", tracking: -.035em)[Vayu]
  #v(-10mm)
  #sans([An encrypted, delay-tolerant messenger], size: 21pt)
  #v(14mm)
  #image("../assets/vayu-ink.png", width: 111mm, alt: "Vayu riding an antelope, flanked by two attendants.")
]
#v(1fr)
#rule
#grid(columns: (1fr, auto),
  [#label("Non-exam assessment") \ #sans[]],
  align(right)[#label("Review draft") \ #sans[2026-27]])
#pagebreak()

#v(5pt)
#sans([Contents], size: 27pt, weight: "bold")
#v(6mm)
#context for item in query(heading) {
  let dest = item.location()
  let pages = counter(page).at(dest).first()
  let major = item.level == 1
  if major {v(13pt); rule; v(5pt)}
  block(width: 100%, above: 13pt, below: 13pt,
    link(dest, grid(columns: (18mm, 1fr, auto),
      label(if item.numbering != none {numbering("1.1", ..counter(heading).at(dest))} else {""}),
      sans(item.body, size: if major {13pt} else {11pt}, weight: if major {"bold"} else {"regular"}),
      sans(str(pages), weight: "bold"))))
}
#pagebreak()
#include "chapters/analysis.typ"
#pagebreak()
#include "chapters/design.typ"
#pagebreak()
#include "references.typ"
