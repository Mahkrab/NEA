#let ink = rgb("132d43")
#let teal = rgb("006c69")
#let grey = rgb("455c6b")
#let thin = rgb("bbcbd0")
#let light = rgb("eef4f5")
#let sans(body, size: 10pt, color: ink, weight: "regular") = text(font: "Lato", size: size, fill: color, weight: weight, body)
#let label(s) = sans(text(tracking: .095em, upper(s)), size: 8.5pt, color: teal, weight: "bold")
#let rule = line(length: 100%, stroke: .55pt + thin)
#let sub(s) = block(above: 23pt, below: 12pt, sticky: true, sans(s, size: 14pt, weight: "bold"))
#let intro(body) = block(above: 0pt, below: 21pt)[#set par(leading: .68em)
  #text(size: 14pt, fill: ink, body)]
#let note(body) = block(above: 12pt, below: 14pt)[#set par(leading: 5pt)
  #sans(body, size: 9.5pt, color: grey)]

#let chapter(title) = heading(level: 1, title)
#let section(title) = heading(level: 2, title)
#let labelled(n) = std.label("source-" + str(n))
#let anchor(n) = text(fill: teal, link(labelled(n), [#text(size: .84em)[\[#n\]]]))
#let goal(n) = link(std.label(n), sans(n, color: teal, weight: "bold", size: 9pt))
#let objective(id) = [#label(id) #std.label(id)]
#let matrix(title, widths, headers, ..rows) = block(width: 100%)[
  #set text(size: 11.2pt)
  #set par(leading: 5.4pt)
  #counter("tables").step()
  #context {
    [#label([Table #counter("tables").display()]) #h(4pt) #sans(title, weight: "bold")]
  }
  #v(7pt)
  #table(columns: widths, inset: (x: 7pt, y: 9pt),
    stroke: (x: none, y: .5pt + thin), fill: (_, y) => if y == 0 {light},
    table.header(..headers.map(h => sans(h, weight: "bold", size: 9.5pt))), ..rows)
]
#let panel(title, content, dark: false, height: auto) = block(width: 100%, height: height, inset: 9pt, fill: if dark {ink} else {light})[
  #set par(leading: 5pt, spacing: 7pt)
  #sans(title, weight: "bold", size: 10.5pt, color: if dark {white} else {ink})
  #parbreak()
  #sans(content, size: 9.6pt, color: if dark {white} else {grey})
]
#let fig(caption, body) = figure(body, kind: image, caption: caption, gap: 10pt)
#let report(body) = {
  set document(title: "Vayu — An encrypted, delay-tolerant messenger", description: "A-level Computer Science • Analysis and documented design")
  set text(font: "Libertinus Serif", fill: ink, size: 11.8pt, lang: "en", region: "GB", hyphenate: false)
  set par(leading: .68em, spacing: .95em)
  set heading(numbering: "1.1")
  show heading: h => context {
    let num = counter(heading).display()
    if h.level == 1 {
      if h.numbering != none {block(below: 14pt, label([#num  /  #h.body]))}
    } else {
      block(above: 0pt, below: 18pt, sans([#text(fill: teal)[#num] #std.h(4pt) #h.body], size: 23.5pt, weight: "bold"))
    }
  }
  show raw: set text(font: "DejaVu Sans Mono", size: 9pt)
  show figure.caption: c => align(left, block(width: 100%)[
    #set par(leading: 5pt)
    #sans([#strong(c.supplement + [ ] + context c.counter.display(c.numbering) + [.]) #h(2pt) #c.body], size: 9.5pt, color: grey)
  ])
  set page(paper: "a4", margin: (x: 22mm, top: 26mm, bottom: 24mm),
    header: context if counter(page).get().first() > 1 [
      #sans([*Vayu*]) #h(1fr) #sans([Computer Science  /  7517], color: grey, size: 9pt)
      #v(-5pt)#rule
    ], footer: context if counter(page).get().first() > 1 [
      #rule #v(-3pt)
      #let chapters = query(selector(heading.where(level: 1)).before(here()))
      #sans(if chapters.len() == 0 [Contents] else {chapters.last().body}, color: grey, size: 9pt)
      #h(1fr)#sans(counter(page).display(n => if n < 10 { "0" + str(n) } else { str(n) }), weight: "bold")
    ])
  body
}
