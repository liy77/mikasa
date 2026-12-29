//! Typed signatures of the built-in collection, text, iterator and option
//! methods, so chained calls and closure parameters can be inferred.

/// Placeholders in a signature:
/// `$S` receiver, `$T` element, `$R` `&$T`, `$K`/`$V` map key/value,
/// `$F` closure result, `$G` inside the closure result, `$I` index type.
pub struct Method {
    pub name: &'static str,
    pub params: &'static str,
    pub ret: &'static str,
    pub closure: &'static str,
    pub doc: &'static str,
}

macro_rules! methods {
    ($($name:literal ($params:literal) -> $ret:literal $(=> $closure:literal)? : $doc:literal;)*) => {
        &[$(Method { name: $name, params: $params, ret: $ret, closure: methods!(@c $($closure)?), doc: $doc }),*]
    };
    (@c) => { "" };
    (@c $c:literal) => { $c };
}

pub const ITER: &[Method] = methods! {
    "map"("f") -> "Iter<$F>" => "$T" : "Transforms every element with `f`.";
    "filter"("f") -> "Iter<$T>" => "$R" : "Keeps the elements for which `f` returns true.";
    "filter_map"("f") -> "Iter<$G>" => "$T" : "Keeps and unwraps the `Some` values `f` returns.";
    "flat_map"("f") -> "Iter<$G>" => "$T" : "Maps every element to an iterator and flattens them.";
    "flatten"("") -> "Iter<$G>" : "Flattens one level of nesting.";
    "enumerate"("") -> "Iter<($I, $T)>" : "Pairs every element with its index.";
    "zip"("other") -> "Iter<($T, $G)>" : "Pairs elements of two iterators.";
    "chain"("other") -> "Iter<$T>" : "Appends another iterator.";
    "rev"("") -> "Iter<$T>" : "Reverses the order.";
    "skip"("n: $I") -> "Iter<$T>" : "Skips the first `n` elements.";
    "take"("n: $I") -> "Iter<$T>" : "Keeps only the first `n` elements.";
    "skip_while"("f") -> "Iter<$T>" => "$R" : "Skips elements while `f` holds.";
    "take_while"("f") -> "Iter<$T>" => "$R" : "Keeps elements while `f` holds.";
    "step_by"("n: $I") -> "Iter<$T>" : "Keeps every `n`-th element.";
    "cloned"("") -> "Iter<$C>" : "Clones every referenced element.";
    "copied"("") -> "Iter<$C>" : "Copies every referenced element.";
    "peekable"("") -> "Iter<$T>" : "Allows peeking at the next element.";
    "inspect"("f") -> "Iter<$T>" => "$R" : "Calls `f` on every element as it passes.";
    "collect"("") -> "Vec<$T>" : "Gathers the elements into a collection.";
    "count"("") -> "$I" : "Number of elements.";
    "sum"("") -> "$C" : "Adds up the elements.";
    "product"("") -> "$C" : "Multiplies the elements.";
    "min"("") -> "Option<$T>" : "Smallest element.";
    "max"("") -> "Option<$T>" : "Largest element.";
    "min_by"("f") -> "Option<$T>" => "$R, $R" : "Smallest element by a comparison.";
    "max_by"("f") -> "Option<$T>" => "$R, $R" : "Largest element by a comparison.";
    "min_by_key"("f") -> "Option<$T>" => "$R" : "Smallest element by a key.";
    "max_by_key"("f") -> "Option<$T>" => "$R" : "Largest element by a key.";
    "next"("") -> "Option<$T>" : "Advances and returns the next element.";
    "nth"("n: $I") -> "Option<$T>" : "The `n`-th element.";
    "last"("") -> "Option<$T>" : "The last element.";
    "find"("f") -> "Option<$T>" => "$R" : "First element for which `f` holds.";
    "find_map"("f") -> "Option<$G>" => "$T" : "First `Some` value `f` returns.";
    "position"("f") -> "Option<$I>" => "$T" : "Index of the first element for which `f` holds.";
    "rposition"("f") -> "Option<$I>" => "$T" : "Index of the last element for which `f` holds.";
    "any"("f") -> "bool" => "$T" : "Whether `f` holds for any element.";
    "all"("f") -> "bool" => "$T" : "Whether `f` holds for every element.";
    "for_each"("f") -> "void" => "$T" : "Calls `f` on every element.";
    "fold"("init, f") -> "$F" => "$F0, $T" : "Accumulates the elements into one value.";
    "reduce"("f") -> "Option<$T>" => "$T, $T" : "Combines the elements into one.";
    "partition"("f") -> "(Vec<$T>, Vec<$T>)" => "$R" : "Splits the elements in two.";
    "unzip"("") -> "(Vec<_>, Vec<_>)" : "Splits pairs into two collections.";
    "len"("") -> "$I" : "Number of remaining elements.";
    "peek"("") -> "Option<$R>" : "Looks at the next element.";
    "contains"("value: $R") -> "bool" : "Whether `value` lies within the range.";
};

/// Methods whose meaning in Mikasa's own runtime differs from Rust's.
pub const NATIVE_TEXT: &[Method] = methods! {
    "len"("") -> "int" : "Number of characters.";
    "count"("") -> "int" : "Number of characters.";
    "byte_len"("") -> "int" : "Number of UTF-8 bytes.";
    "byte_at"("index: int") -> "int" : "The UTF-8 byte at `index`, or -1.";
    "split"("separator: &str") -> "Vec<String>" : "The parts of the text between separators.";
    "lines"("") -> "Vec<String>" : "The lines of the text.";
    "chars"("") -> "Vec<String>" : "The characters of the text.";
    "find"("needle: &str") -> "int" : "Byte offset of `needle`, or -1.";
    "slice"("start: int, end: int") -> "String" : "The text between the byte offsets `start` and `end`.";
    "char_at"("index: int") -> "String" : "The character at `index`.";
    "trim"("") -> "String" : "Removes surrounding whitespace.";
    "trim_start"("") -> "String" : "Removes leading whitespace.";
    "trim_end"("") -> "String" : "Removes trailing whitespace.";
    "starts_with"("prefix: &str") -> "bool" : "Whether the text starts with `prefix`.";
    "ends_with"("suffix: &str") -> "bool" : "Whether the text ends with `suffix`.";
    "contains"("needle: &str") -> "bool" : "Whether `needle` occurs.";
    "replace"("from: &str, to: &str") -> "String" : "Replaces every occurrence of `from`.";
};

pub const NATIVE_VEC: &[Method] = methods! {
    "len"("") -> "int" : "Number of elements.";
    "count"("") -> "int" : "Number of elements.";
    "iter"("") -> "Vec<$T>" : "The elements, ready for chaining.";
    "into_iter"("") -> "Vec<$T>" : "A cursor over the elements.";
    "next"("") -> "Option<$T>" : "Takes the next element.";
    "collect"("") -> "Vec<$T>" : "The elements as a list.";
    "map"("f") -> "Vec<$F>" => "$T" : "A new list with `f` applied to every element.";
    "filter"("f") -> "Vec<$T>" => "$T" : "A new list with the elements for which `f` holds.";
    "for_each"("f") -> "void" => "$T" : "Calls `f` on every element.";
    "any"("f") -> "bool" => "$T" : "Whether `f` holds for any element.";
    "all"("f") -> "bool" => "$T" : "Whether `f` holds for every element.";
    "find"("f") -> "Option<$T>" => "$T" : "First element for which `f` holds.";
    "reduce"("init, f") -> "$F" => "$F0, $T" : "Accumulates the elements into one value.";
    "first"("") -> "Option<$T>" : "The first element.";
    "last"("") -> "Option<$T>" : "The last element.";
    "get"("index: int") -> "Option<$T>" : "The element at `index`.";
    "contains"("value: $T") -> "bool" : "Whether `value` is present.";
    "rev"("") -> "Vec<$T>" : "The elements in reverse order.";
    "reversed"("") -> "Vec<$T>" : "The elements in reverse order.";
    "sorted"("") -> "Vec<$T>" : "The elements in sorted order.";
    "sum"("") -> "$T" : "Adds up the elements.";
    "skip"("n: int") -> "Vec<$T>" : "The elements after the first `n`.";
    "take"("n: int") -> "Vec<$T>" : "The first `n` elements.";
    "join"("separator: &str") -> "String" : "Joins the elements into text.";
    "push"("value: $T") -> "void" : "Appends `value`.";
};

pub const NATIVE_NUMBER: &[Method] = methods! {
    "to_float"("") -> "float" : "The value as a float.";
};

pub const VEC: &[Method] = methods! {
    "iter"("") -> "Iter<$R>" : "Iterator over references to the elements.";
    "iter_mut"("") -> "Iter<&mut $T>" : "Iterator over mutable references to the elements.";
    "into_iter"("") -> "Iter<$T>" : "Consuming iterator over the elements.";
    "map"("f") -> "Vec<$F>" => "$T" : "A new list with `f` applied to every element.";
    "filter"("f") -> "Vec<$T>" => "$T" : "A new list with the elements for which `f` holds.";
    "first"("") -> "Option<$R>" : "The first element.";
    "last"("") -> "Option<$R>" : "The last element.";
    "get"("index: $I") -> "Option<$R>" : "The element at `index`.";
    "get_mut"("index: $I") -> "Option<&mut $T>" : "A mutable reference to the element at `index`.";
    "pop"("") -> "Option<$T>" : "Removes and returns the last element.";
    "remove"("index: $I") -> "$T" : "Removes and returns the element at `index`.";
    "swap_remove"("index: $I") -> "$T" : "Removes the element at `index`, moving the last one in.";
    "push"("value: $T") -> "void" : "Appends `value`.";
    "insert"("index: $I, value: $T") -> "void" : "Inserts `value` at `index`.";
    "extend"("items") -> "void" : "Appends every item.";
    "extend_from_slice"("items: &[$T]") -> "void" : "Appends the items of a slice.";
    "retain"("f") -> "void" => "$R" : "Keeps only the elements for which `f` holds.";
    "dedup"("") -> "void" : "Removes consecutive duplicates.";
    "dedup_by_key"("f") -> "void" => "&mut $T" : "Removes consecutive duplicates by key.";
    "sort"("") -> "void" : "Sorts in place.";
    "sort_by"("f") -> "void" => "$R, $R" : "Sorts by a comparison.";
    "sort_by_key"("f") -> "void" => "$R" : "Sorts by a key.";
    "sort_unstable"("") -> "void" : "Sorts in place without keeping equal order.";
    "sort_unstable_by"("f") -> "void" => "$R, $R" : "Sorts by a comparison.";
    "sort_unstable_by_key"("f") -> "void" => "$R" : "Sorts by a key.";
    "reverse"("") -> "void" : "Reverses in place.";
    "contains"("value: $R") -> "bool" : "Whether `value` is present.";
    "binary_search"("value: $R") -> "Result<$I, $I>" : "Index of `value` in a sorted list.";
    "windows"("n: $I") -> "Iter<&[$T]>" : "Overlapping windows of `n` elements.";
    "chunks"("n: $I") -> "Iter<&[$T]>" : "Consecutive chunks of `n` elements.";
    "join"("separator: &str") -> "String" : "Joins the elements into text.";
    "concat"("") -> "String" : "Concatenates the elements.";
    "to_vec"("") -> "Vec<$T>" : "Copies into a new list.";
    "as_slice"("") -> "&[$T]" : "Views the elements as a slice.";
    "split_at"("index: $I") -> "(&[$T], &[$T])" : "Splits into two slices.";
    "drain"("range") -> "Iter<$T>" : "Removes and iterates a range.";
    "resize"("len: $I, value: $T") -> "void" : "Resizes the list.";
    "len"("") -> "$I" : "Number of elements.";
    "is_empty"("") -> "bool" : "Whether there are no elements.";
    "capacity"("") -> "$I" : "Allocated capacity.";
    "clear"("") -> "void" : "Removes every element.";
    "truncate"("len: $I") -> "void" : "Shortens the list.";
};

pub const TEXT: &[Method] = methods! {
    "clear"("") -> "void" : "Removes all the text.";
    "insert"("index: $I, c: char") -> "void" : "Inserts a character at `index`.";
    "insert_str"("index: $I, text: &str") -> "void" : "Inserts text at `index`.";
    "split"("pattern") -> "Iter<&str>" => "char" : "Splits the text on `pattern`.";
    "rsplit"("pattern") -> "Iter<&str>" => "char" : "Splits the text from the end.";
    "splitn"("n: $I, pattern") -> "Iter<&str>" => "char" : "Splits into at most `n` parts.";
    "rsplitn"("n: $I, pattern") -> "Iter<&str>" => "char" : "Splits from the end into at most `n` parts.";
    "split_whitespace"("") -> "Iter<&str>" : "Splits on whitespace.";
    "split_once"("pattern") -> "Option<(&str, &str)>" => "char" : "Splits at the first match.";
    "rsplit_once"("pattern") -> "Option<(&str, &str)>" => "char" : "Splits at the last match.";
    "lines"("") -> "Iter<&str>" : "Iterator over the lines.";
    "chars"("") -> "Iter<char>" : "Iterator over the characters.";
    "char_indices"("") -> "Iter<($I, char)>" : "Characters with their byte offsets.";
    "bytes"("") -> "Iter<u8>" : "Iterator over the bytes.";
    "as_bytes"("") -> "&[u8]" : "The UTF-8 bytes.";
    "as_str"("") -> "&str" : "Views the text as `&str`.";
    "trim"("") -> "&str" : "Removes surrounding whitespace.";
    "trim_start"("") -> "&str" : "Removes leading whitespace.";
    "trim_end"("") -> "&str" : "Removes trailing whitespace.";
    "trim_matches"("pattern") -> "&str" => "char" : "Removes matching characters at both ends.";
    "trim_start_matches"("pattern") -> "&str" => "char" : "Removes leading matches.";
    "trim_end_matches"("pattern") -> "&str" => "char" : "Removes trailing matches.";
    "strip_prefix"("prefix") -> "Option<&str>" => "char" : "The rest after `prefix`.";
    "strip_suffix"("suffix") -> "Option<&str>" => "char" : "The rest before `suffix`.";
    "starts_with"("pattern") -> "bool" => "char" : "Whether the text starts with `pattern`.";
    "ends_with"("pattern") -> "bool" => "char" : "Whether the text ends with `pattern`.";
    "contains"("pattern") -> "bool" => "char" : "Whether `pattern` occurs.";
    "find"("pattern") -> "Option<$I>" => "char" : "Byte offset of the first match.";
    "rfind"("pattern") -> "Option<$I>" => "char" : "Byte offset of the last match.";
    "replace"("from, to: &str") -> "String" => "char" : "Replaces every match.";
    "replacen"("from, to: &str, n: $I") -> "String" => "char" : "Replaces up to `n` matches.";
    "repeat"("n: $I") -> "String" : "Repeats the text `n` times.";
    "to_uppercase"("") -> "String" : "Uppercase copy.";
    "to_lowercase"("") -> "String" : "Lowercase copy.";
    "to_ascii_uppercase"("") -> "String" : "ASCII uppercase copy.";
    "to_ascii_lowercase"("") -> "String" : "ASCII lowercase copy.";
    "eq_ignore_ascii_case"("other: &str") -> "bool" : "ASCII case-insensitive equality.";
    "to_string"("") -> "String" : "An owned copy.";
    "to_owned"("") -> "String" : "An owned copy.";
    "into"("") -> "String" : "Converts the text.";
    "parse"("") -> "Result<$G, _>" : "Parses the text into another type.";
    "get"("range") -> "Option<&str>" : "A slice of the text.";
    "len"("") -> "$I" : "Length in bytes.";
    "is_empty"("") -> "bool" : "Whether the text is empty.";
    "push"("c: char") -> "void" : "Appends a character.";
    "push_str"("text: &str") -> "void" : "Appends text.";
    "pop"("") -> "Option<char>" : "Removes the last character.";
    "retain"("f") -> "void" => "char" : "Keeps the characters for which `f` holds.";
    "matches"("pattern") -> "Iter<&str>" => "char" : "Every match of `pattern`.";
    "match_indices"("pattern") -> "Iter<($I, &str)>" => "char" : "Every match with its offset.";
    "is_char_boundary"("index: $I") -> "bool" : "Whether `index` starts a character.";
};

pub const OPTION: &[Method] = methods! {
    "map"("f") -> "Option<$F>" => "$T" : "Transforms the contained value.";
    "and_then"("f") -> "Option<$G>" => "$T" : "Chains another optional step.";
    "filter"("f") -> "Option<$T>" => "$R" : "Keeps the value only if `f` holds.";
    "or_else"("f") -> "Option<$T>" : "Falls back to the result of `f`.";
    "or"("other: Option<$T>") -> "Option<$T>" : "Falls back to `other`.";
    "unwrap"("") -> "$T" : "The contained value.";
    "expect"("message: &str") -> "$T" : "The contained value, or fails with `message`.";
    "unwrap_or"("fallback: $T") -> "$T" : "The contained value or `fallback`.";
    "unwrap_or_else"("f") -> "$T" : "The contained value or the result of `f`.";
    "unwrap_or_default"("") -> "$T" : "The contained value or its default.";
    "map_or"("fallback, f") -> "$F" => "$T" : "Transforms the value or returns `fallback`.";
    "map_or_else"("fallback, f") -> "$F" => "$T" : "Transforms the value or computes a fallback.";
    "is_some"("") -> "bool" : "Whether a value is present.";
    "is_none"("") -> "bool" : "Whether no value is present.";
    "is_some_and"("f") -> "bool" => "$T" : "Whether a value is present and `f` holds.";
    "is_none_or"("f") -> "bool" => "$T" : "Whether no value is present or `f` holds.";
    "ok_or"("error") -> "Result<$T, $G>" : "Converts into a `Result`.";
    "ok_or_else"("f") -> "Result<$T, $F>" : "Converts into a `Result`.";
    "as_ref"("") -> "Option<$R>" : "Borrows the contained value.";
    "as_mut"("") -> "Option<&mut $T>" : "Mutably borrows the contained value.";
    "as_deref"("") -> "Option<$D>" : "Dereferences the contained value.";
    "cloned"("") -> "Option<$C>" : "Clones the referenced value.";
    "copied"("") -> "Option<$C>" : "Copies the referenced value.";
    "take"("") -> "Option<$T>" : "Takes the value out.";
    "replace"("value: $T") -> "Option<$T>" : "Replaces the value.";
    "iter"("") -> "Iter<$R>" : "Iterates over the contained value.";
    "into_iter"("") -> "Iter<$T>" : "Consumes and iterates over the value.";
    "zip"("other") -> "Option<($T, $G)>" : "Pairs two present values.";
    "flatten"("") -> "$T" : "Flattens a nested option.";
    "get_or_insert"("value: $T") -> "&mut $T" : "Inserts `value` if empty.";
    "get_or_insert_with"("f") -> "&mut $T" : "Inserts the result of `f` if empty.";
    "inspect"("f") -> "Option<$T>" => "$R" : "Calls `f` on the value.";
};

pub const RESULT: &[Method] = methods! {
    "map"("f") -> "Result<$F, $E>" => "$T" : "Transforms the success value.";
    "map_err"("f") -> "Result<$T, $F>" => "$E" : "Transforms the error.";
    "and_then"("f") -> "Result<$G, $E>" => "$T" : "Chains another fallible step.";
    "or_else"("f") -> "Result<$T, $E>" => "$E" : "Recovers from an error.";
    "unwrap"("") -> "$T" : "The success value.";
    "expect"("message: &str") -> "$T" : "The success value, or fails with `message`.";
    "unwrap_or"("fallback: $T") -> "$T" : "The success value or `fallback`.";
    "unwrap_or_else"("f") -> "$T" => "$E" : "The success value or the result of `f`.";
    "unwrap_or_default"("") -> "$T" : "The success value or its default.";
    "ok"("") -> "Option<$T>" : "The success value as an option.";
    "err"("") -> "Option<$E>" : "The error as an option.";
    "is_ok"("") -> "bool" : "Whether it succeeded.";
    "is_err"("") -> "bool" : "Whether it failed.";
    "is_ok_and"("f") -> "bool" => "$T" : "Whether it succeeded and `f` holds.";
    "as_ref"("") -> "Result<$R, &$E>" : "Borrows the contents.";
    "map_or"("fallback, f") -> "$F" => "$T" : "Transforms the value or returns `fallback`.";
    "inspect"("f") -> "Result<$T, $E>" => "$R" : "Calls `f` on the success value.";
};

pub const MAP: &[Method] = methods! {
    "get"("key: &$K") -> "Option<&$V>" : "The value for `key`.";
    "get_mut"("key: &$K") -> "Option<&mut $V>" : "A mutable reference to the value for `key`.";
    "insert"("key: $K, value: $V") -> "Option<$V>" : "Inserts and returns the previous value.";
    "remove"("key: &$K") -> "Option<$V>" : "Removes and returns the value.";
    "contains_key"("key: &$K") -> "bool" : "Whether `key` is present.";
    "keys"("") -> "Iter<&$K>" : "Iterator over the keys.";
    "values"("") -> "Iter<&$V>" : "Iterator over the values.";
    "values_mut"("") -> "Iter<&mut $V>" : "Iterator over mutable values.";
    "into_keys"("") -> "Iter<$K>" : "Consuming iterator over the keys.";
    "into_values"("") -> "Iter<$V>" : "Consuming iterator over the values.";
    "iter"("") -> "Iter<(&$K, &$V)>" : "Iterator over key-value pairs.";
    "iter_mut"("") -> "Iter<(&$K, &mut $V)>" : "Iterator over mutable key-value pairs.";
    "into_iter"("") -> "Iter<($K, $V)>" : "Consuming iterator over key-value pairs.";
    "entry"("key: $K") -> "Entry<$K, $V>" : "The entry for `key`.";
    "retain"("f") -> "void" => "&$K, &mut $V" : "Keeps the pairs for which `f` holds.";
    "len"("") -> "$I" : "Number of entries.";
    "is_empty"("") -> "bool" : "Whether the map is empty.";
    "clear"("") -> "void" : "Removes every entry.";
};

pub const ENTRY: &[Method] = methods! {
    "or_insert"("value: $V") -> "&mut $V" : "Inserts `value` if absent.";
    "or_insert_with"("f") -> "&mut $V" : "Inserts the result of `f` if absent.";
    "or_default"("") -> "&mut $V" : "Inserts the default if absent.";
    "and_modify"("f") -> "Entry<$K, $V>" => "&mut $V" : "Modifies a present value.";
};

pub const SET: &[Method] = methods! {
    "insert"("value: $T") -> "bool" : "Adds `value`.";
    "contains"("value: $R") -> "bool" : "Whether `value` is present.";
    "remove"("value: $R") -> "bool" : "Removes `value`.";
    "iter"("") -> "Iter<$R>" : "Iterator over the elements.";
    "into_iter"("") -> "Iter<$T>" : "Consuming iterator over the elements.";
    "union"("other") -> "Iter<$R>" : "Elements in either set.";
    "intersection"("other") -> "Iter<$R>" : "Elements in both sets.";
    "difference"("other") -> "Iter<$R>" : "Elements only in this set.";
    "retain"("f") -> "void" => "$R" : "Keeps the elements for which `f` holds.";
    "len"("") -> "$I" : "Number of elements.";
    "is_empty"("") -> "bool" : "Whether the set is empty.";
};

pub const CHAR: &[Method] = methods! {
    "is_alphabetic"("") -> "bool" : "Whether it is a letter.";
    "is_alphanumeric"("") -> "bool" : "Whether it is a letter or digit.";
    "is_numeric"("") -> "bool" : "Whether it is numeric.";
    "is_whitespace"("") -> "bool" : "Whether it is whitespace.";
    "is_uppercase"("") -> "bool" : "Whether it is uppercase.";
    "is_lowercase"("") -> "bool" : "Whether it is lowercase.";
    "is_ascii"("") -> "bool" : "Whether it is ASCII.";
    "is_ascii_digit"("") -> "bool" : "Whether it is an ASCII digit.";
    "is_ascii_alphabetic"("") -> "bool" : "Whether it is an ASCII letter.";
    "is_ascii_alphanumeric"("") -> "bool" : "Whether it is an ASCII letter or digit.";
    "is_ascii_uppercase"("") -> "bool" : "Whether it is an ASCII uppercase letter.";
    "is_ascii_lowercase"("") -> "bool" : "Whether it is an ASCII lowercase letter.";
    "is_ascii_whitespace"("") -> "bool" : "Whether it is ASCII whitespace.";
    "is_ascii_punctuation"("") -> "bool" : "Whether it is ASCII punctuation.";
    "is_ascii_hexdigit"("") -> "bool" : "Whether it is a hex digit.";
    "is_control"("") -> "bool" : "Whether it is a control character.";
    "is_digit"("radix: u32") -> "bool" : "Whether it is a digit in `radix`.";
    "to_digit"("radix: u32") -> "Option<u32>" : "The digit value in `radix`.";
    "to_ascii_uppercase"("") -> "char" : "ASCII uppercase.";
    "to_ascii_lowercase"("") -> "char" : "ASCII lowercase.";
    "to_uppercase"("") -> "Iter<char>" : "Uppercase characters.";
    "to_lowercase"("") -> "Iter<char>" : "Lowercase characters.";
    "len_utf8"("") -> "$I" : "Length in UTF-8 bytes.";
    "to_string"("") -> "String" : "The character as text.";
};

pub const NUMBER: &[Method] = methods! {
    "abs"("") -> "$S" : "Absolute value.";
    "unsigned_abs"("") -> "$S" : "Absolute value as unsigned.";
    "abs_diff"("other: $S") -> "$S" : "Absolute difference.";
    "min"("other: $S") -> "$S" : "The smaller value.";
    "max"("other: $S") -> "$S" : "The larger value.";
    "clamp"("low: $S, high: $S") -> "$S" : "Limits the value to a range.";
    "pow"("exp: u32") -> "$S" : "Raises to a power.";
    "powi"("exp: i32") -> "$S" : "Raises to an integer power.";
    "powf"("exp: $S") -> "$S" : "Raises to a power.";
    "sqrt"("") -> "$S" : "Square root.";
    "floor"("") -> "$S" : "Rounds down.";
    "ceil"("") -> "$S" : "Rounds up.";
    "round"("") -> "$S" : "Rounds to nearest.";
    "trunc"("") -> "$S" : "Drops the fraction.";
    "fract"("") -> "$S" : "The fractional part.";
    "signum"("") -> "$S" : "The sign.";
    "recip"("") -> "$S" : "The reciprocal.";
    "sin"("") -> "$S" : "Sine.";
    "cos"("") -> "$S" : "Cosine.";
    "tan"("") -> "$S" : "Tangent.";
    "exp"("") -> "$S" : "Exponential.";
    "ln"("") -> "$S" : "Natural logarithm.";
    "log2"("") -> "$S" : "Base-2 logarithm.";
    "log10"("") -> "$S" : "Base-10 logarithm.";
    "saturating_add"("other: $S") -> "$S" : "Adds, saturating at the bounds.";
    "saturating_sub"("other: $S") -> "$S" : "Subtracts, saturating at the bounds.";
    "saturating_mul"("other: $S") -> "$S" : "Multiplies, saturating at the bounds.";
    "wrapping_add"("other: $S") -> "$S" : "Adds with wraparound.";
    "wrapping_sub"("other: $S") -> "$S" : "Subtracts with wraparound.";
    "wrapping_mul"("other: $S") -> "$S" : "Multiplies with wraparound.";
    "checked_add"("other: $S") -> "Option<$S>" : "Adds, or `None` on overflow.";
    "checked_sub"("other: $S") -> "Option<$S>" : "Subtracts, or `None` on overflow.";
    "checked_mul"("other: $S") -> "Option<$S>" : "Multiplies, or `None` on overflow.";
    "checked_div"("other: $S") -> "Option<$S>" : "Divides, or `None` on failure.";
    "rem_euclid"("other: $S") -> "$S" : "Non-negative remainder.";
    "div_euclid"("other: $S") -> "$S" : "Euclidean division.";
    "is_nan"("") -> "bool" : "Whether it is NaN.";
    "is_finite"("") -> "bool" : "Whether it is finite.";
    "is_power_of_two"("") -> "bool" : "Whether it is a power of two.";
    "count_ones"("") -> "u32" : "Number of set bits.";
    "leading_zeros"("") -> "u32" : "Number of leading zero bits.";
    "trailing_zeros"("") -> "u32" : "Number of trailing zero bits.";
    "to_string"("") -> "String" : "The number as text.";
};

pub const BOOL: &[Method] = methods! {
    "then"("f") -> "Option<$F>" : "`Some(f())` when true.";
    "then_some"("value") -> "Option<$G>" : "`Some(value)` when true.";
    "to_string"("") -> "String" : "The boolean as text.";
};

pub const COMMON: &[Method] = methods! {
    "clone"("") -> "$S" : "A copy of the value.";
    "to_owned"("") -> "$S" : "An owned copy of the value.";
    "to_string"("") -> "String" : "The value as text.";
    "cmp"("other: &$S") -> "Ordering" : "Compares two values.";
    "partial_cmp"("other: &$S") -> "Option<Ordering>" : "Compares two values.";
    "eq"("other: &$S") -> "bool" : "Whether the values are equal.";
    "as_ref"("") -> "&$S" : "Borrows the value.";
    "as_mut"("") -> "&mut $S" : "Mutably borrows the value.";
};

pub const LOCK: &[Method] = methods! {
    "lock"("") -> "Result<&mut $T, _>" : "Locks the mutex.";
    "read"("") -> "Result<&$T, _>" : "Takes a read lock.";
    "write"("") -> "Result<&mut $T, _>" : "Takes a write lock.";
    "borrow"("") -> "&$T" : "Borrows the value.";
    "borrow_mut"("") -> "&mut $T" : "Mutably borrows the value.";
    "get"("") -> "$T" : "Copies the value.";
    "set"("value: $T") -> "void" : "Replaces the value.";
    "into_inner"("") -> "$T" : "Consumes the wrapper.";
    "take"("") -> "$T" : "Takes the value.";
    "replace"("value: $T") -> "$T" : "Replaces and returns the old value.";
};

pub const ATOMIC: &[Method] = methods! {
    "load"("order: Ordering") -> "$T" : "Reads the value.";
    "store"("value: $T, order: Ordering") -> "void" : "Writes the value.";
    "swap"("value: $T, order: Ordering") -> "$T" : "Replaces and returns the old value.";
    "fetch_add"("value: $T, order: Ordering") -> "$T" : "Adds and returns the old value.";
    "fetch_sub"("value: $T, order: Ordering") -> "$T" : "Subtracts and returns the old value.";
};

pub const PATH: &[Method] = methods! {
    "join"("part") -> "PathBuf" : "Appends a component.";
    "parent"("") -> "Option<&Path>" : "The parent directory.";
    "file_name"("") -> "Option<&OsStr>" : "The final component.";
    "file_stem"("") -> "Option<&OsStr>" : "The final component without extension.";
    "extension"("") -> "Option<&OsStr>" : "The extension.";
    "with_extension"("ext") -> "PathBuf" : "Replaces the extension.";
    "exists"("") -> "bool" : "Whether the path exists.";
    "is_file"("") -> "bool" : "Whether it is a file.";
    "is_dir"("") -> "bool" : "Whether it is a directory.";
    "display"("") -> "Display" : "A printable view.";
    "to_str"("") -> "Option<&str>" : "The path as text.";
    "to_string_lossy"("") -> "Cow<str>" : "The path as text, replacing invalid bytes.";
    "to_path_buf"("") -> "PathBuf" : "An owned copy.";
    "as_path"("") -> "&Path" : "Views as a path.";
    "starts_with"("base") -> "bool" : "Whether it starts with `base`.";
    "ends_with"("child") -> "bool" : "Whether it ends with `child`.";
    "strip_prefix"("base") -> "Result<&Path, _>" : "The rest after `base`.";
    "canonicalize"("") -> "Result<PathBuf, _>" : "The absolute, normalized path.";
    "push"("part") -> "void" : "Appends a component in place.";
    "pop"("") -> "bool" : "Removes the last component.";
};

pub const TIME: &[Method] = methods! {
    "elapsed"("") -> "Duration" : "Time since this instant.";
    "as_secs"("") -> "u64" : "Whole seconds.";
    "as_millis"("") -> "u128" : "Whole milliseconds.";
    "as_micros"("") -> "u128" : "Whole microseconds.";
    "as_nanos"("") -> "u128" : "Whole nanoseconds.";
    "as_secs_f64"("") -> "f64" : "Seconds as a float.";
    "as_secs_f32"("") -> "f32" : "Seconds as a float.";
    "duration_since"("earlier") -> "Duration" : "Time between two instants.";
};

pub const JSON: &[Method] = methods! {
    "as_str"("") -> "Option<&str>" : "The value as text.";
    "as_u64"("") -> "Option<u64>" : "The value as an unsigned integer.";
    "as_i64"("") -> "Option<i64>" : "The value as an integer.";
    "as_f64"("") -> "Option<f64>" : "The value as a float.";
    "as_bool"("") -> "Option<bool>" : "The value as a boolean.";
    "as_array"("") -> "Option<&Vec<serde_json::Value>>" : "The value as an array.";
    "as_array_mut"("") -> "Option<&mut Vec<serde_json::Value>>" : "The value as a mutable array.";
    "as_object"("") -> "Option<&serde_json::Map<String, serde_json::Value>>" : "The value as an object.";
    "as_object_mut"("") -> "Option<&mut serde_json::Map<String, serde_json::Value>>" : "The value as a mutable object.";
    "get"("key") -> "Option<&serde_json::Value>" : "A field or element.";
    "get_mut"("key") -> "Option<&mut serde_json::Value>" : "A mutable field or element.";
    "pointer"("path: &str") -> "Option<&serde_json::Value>" : "The value at a JSON pointer.";
    "is_null"("") -> "bool" : "Whether it is null.";
    "is_string"("") -> "bool" : "Whether it is text.";
    "is_array"("") -> "bool" : "Whether it is an array.";
    "is_object"("") -> "bool" : "Whether it is an object.";
    "is_number"("") -> "bool" : "Whether it is a number.";
    "is_boolean"("") -> "bool" : "Whether it is a boolean.";
    "take"("") -> "serde_json::Value" : "Takes the value.";
};
