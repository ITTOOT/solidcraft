//! A design keeps its layers (`layers`): the definition a model builder gives with `layers.define`
//! (the categories, areas and PLCs, and the component or canvas each layer shows) and what the
//! Show / hide panel hides, by category, area, PLC and layer. Older designs need no
//! transformation: they have no layers, and nothing about them changes. The last release opens a
//! design that has layers with the newer-format warning, draws what the design's own visibility
//! shows (the hidden placements are saved as before), and keeps the layers for its next save.
