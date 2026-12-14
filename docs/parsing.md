# Parsing

`mf2_rs::parse` turns source text into a `Message`.

```rust
let message = mf2_rs::parse("Hello, {$name}!")?;
```

It returns an error for a message that is not well-formed (`Mf2Error::Syntax`, with the byte offset where parsing stopped) and for one that breaks a rule of the specification, such as a `.match` with no catch-all variant.
See [Errors](errors.md) for the list.

Parsing does not need a locale or any values, so a message is parsed once and kept.

## The syntax in short

A simple message is text with placeholders.

```
Hello, {$name}!
```

| In a placeholder                           | Meaning                                                 |
| ------------------------------------------ | ------------------------------------------------------- |
| `{$name}`                                  | The value of a variable                                 |
| `{$count :number}`                         | A variable, shown by a function                         |
| `{$count :number minimumFractionDigits=2}` | A function with an option                               |
| `{42 :number}`, `{\|two words\| :string}`  | A literal, unquoted or quoted                           |
| `{:app:now}`                               | A function with no operand                              |
| `{#b}`, `{/b}`, `{#br/}`                   | Markup: open, close, standalone                         |
| `{$name @note=\|shown in the title\|}`     | An attribute, kept for tools and not used in formatting |

`\{`, `\}`, `\|` and `\\` write those characters as text.

A complex message starts with a declaration, `.match` or `{{`.

```
.input {$count :number}
.local $shown = {$count :number minimumFractionDigits=1}
.match $count
0   {{Nothing yet}}
one {{{$shown} file}}
*   {{{$shown} files}}
```

- `.input` gives a function to a value passed to the message.
- `.local` names the value of an expression.
- `.match` chooses one variant by the keys in front of it, one key for each selector, with `*` as the catch-all.
  A selector is a variable that a declaration gave a function.
- A pattern in a complex message is written between `{{` and `}}`.

## The parsed message

`mf2_rs::ast` holds the types, which follow the data model of the specification.

```rust
pub enum Message {
    Simple(Pattern),
    Complex { declarations: Vec<Declaration>, body: ComplexBody },
}
```

- `Pattern` is a list of `PatternPart`: `Text`, `Expression` or `Markup`.
- `Expression` has an optional `operand` (a literal or a variable), an optional `function` with its options, and its attributes.
- `ComplexBody` is a `Pattern` or a `Matcher`, which has the selector names and the variants.
- `Declaration` is `Input` or `Local`.

Escapes are already replaced by their characters.
Variable names and variant keys are in Unicode Normalization Form C, because the specification compares them that way.
