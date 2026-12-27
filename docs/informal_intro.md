
Written for r/ProgrammingLanguages

Hi everyone, I had an idea for a markup language for building documents and interative user interfaces. I've built it into a language called DirectedType. I hope you'll find the challenges of this kind of language a welcome change from thinking about the formalities of systems langauages.

If you're like me -- just an occasional html/css user -- I'm sure you find yourself frustrated having to lookup special incantations for pretty basic layout designs. What's worse is that certain layouts and stylings in HTML/CSS are incompatible with each other and fallback to opaque defaults. So, you never really know why your layout isn't acting as you intended.

The basic idea of DirectedType takes an opposite approach -- all layout and styling properties are determined by explicit formula written in the language. You can center a component of text width something as direct as:

```
\MyComponent(
    x: parent.x + (parent.width - self.width)/2,
    y: parent.y + (parent.height - self.height)/2,
)
```

Or you can take advantage of built-in components that do the same:
```
\Center ( \MyComponent }
```

While there is an HTML-style DOM of components, there is also a DAG (directed acylic graph) of properties and their defintions in terms of other properties. Evaluation of expressions in the DAG make for quick and deterministic calculations of the layout.

One of my concerns with this basic idea was whether I could create a langauge that was expressive enough to build complicated UIs and documents without being bogged down with writing expressions on every component. The markup itself needs to read well as a document.

DirectedType allows you to make reusable components while being entirely declarative and not doing any macro substitution. The language is statically typed. Components can be paired with code for building application logic, but the boundary between declarative and imperative part is very clear. DirectedType doesn't feature loops, functions, or any real computations that could be considered Turing complete. And yet, it provides a library of containers whose layouts are expressed entirely within the language itself. The main exception is that typographic layout algorithms and hyphenation  are built into the compiler.

Here's an example of the standard \Pad component:
```
\export \Component Pad(
    x: Distance,
    y: Distance,
    width: Distance,
    padding: Distance = 0px,
    padding_x: Distance = padding,
    padding_y: Distance = padding,
    padding_left: Distance = padding_x,
    padding_right: Distance = padding_x,
    padding_top: Distance = padding_y,
    padding_bottom: Distance = padding_y
) {
    \assert children.len == 1 as "Should have only one child.";
    \assert padding_left + padding_right <= width as "Pad horizontal padding exceeds container width.";
    \alias height = only(children.height) + padding_top + padding_bottom;

    \Children(
        x: x + padding_left,
        y: y + padding_top,
        width: width - padding_left - padding_right
    )
}
```

The langauge also has an interesting system of assertions that are proved to hold across all page/media sizes. That can provide assurances that columns are never too narrow and layouts don't break down.

DirectedType comes with an interactive viewer, static image output, and PDF output. It could be used today for native userinterfaces, but 











