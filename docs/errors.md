# Errors

`Mf2Error` has one variant for each error of the specification.
It implements `std::error::Error` and `Display`.

## From `parse`

A message with one of these is not returned.

| Error                                    | When                                                                            |
| ---------------------------------------- | ------------------------------------------------------------------------------- |
| `Syntax { message, position }`           | The source is not well-formed. `position` is a byte offset.                     |
| `VariantKeyMismatch { selectors, keys }` | A variant has a different number of keys than there are selectors.              |
| `MissingFallbackVariant`                 | No variant has only `*` keys.                                                   |
| `MissingSelectorAnnotation(name)`        | A selector does not lead back to a declaration with a function.                 |
| `DuplicateDeclaration(name)`             | A variable is declared twice, or declared after an earlier declaration used it. |
| `DuplicateOptionName(name)`              | An option is given twice in one expression or markup.                           |
| `DuplicateVariant`                       | Two variants have the same keys.                                                |

## From formatting

Formatting returns text whatever happens, and lists these in `FormattedParts::errors`.

| Error                                        | When                                                                    | Shown as                                                       |
| -------------------------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------------------- |
| `UnresolvedVariable(name)`                   | A variable has no value.                                                | `{$name}`                                                      |
| `UnknownFunction(name)`                      | A function is not registered.                                           | The operand, as `{$name}` or `{\|literal\|}`, or `{:function}` |
| `BadOperand { function, message }`           | A function cannot use its operand, such as text given to `:number`.     | The operand                                                    |
| `BadOption { function, option, message }`    | An option cannot be used.                                               | The value, with the option ignored                             |
| `BadSelector(name)`                          | A selector has no value, or its function cannot select.                 | The catch-all variant, unless another selector decides         |
| `BadVariantKey { function, key }`            | A key is not one the selector understands, such as `lots` for a number. | That variant is not chosen                                     |
| `UnsupportedOperation { function, message }` | A function was asked for something it does not do.                      | The operand                                                    |
| `Function { function, message }`             | A function failed for a reason of its own.                              | The operand                                                    |

The enum is `#[non_exhaustive]`, so a `match` on it needs a `_` arm.

## Handling them

```rust
let formatted = resolver.format_in(&message, &variables, locale);

for error in &formatted.errors {
    log::warn!("message {key}: {error}");
}

let text = formatted.to_string();
```

A missing value is a mistake in the calling code and a bad key is a mistake in the message, so both are worth logging where a developer or translator will see them.
The text is still safe to show.
