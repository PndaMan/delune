"""Just enough Swift reading for the checks in this folder: no compiler, no packages.

`blank` empties strings and comments but keeps every character's position, so brackets and
commas can be counted safely and an offset still points at the same place in the file.
"""


def blank(source: str) -> str:
    out = list(source)
    i, n = 0, len(source)

    def wipe(start: int, end: int) -> None:
        for k in range(start, min(end, n)):
            if out[k] != "\n":
                out[k] = " "

    def string_end(start: int) -> int:
        """The offset after the string literal that starts at `start` (its first # or quote)."""
        hashes = 0
        while source[start + hashes] == "#":
            hashes += 1
        at = start + hashes
        quote = '"""' if source.startswith('"""', at) else '"'
        close, escape = quote + "#" * hashes, "\\" + "#" * hashes
        at += len(quote)
        while at < n:
            if source.startswith(close, at):
                return at + len(close)
            if source.startswith(escape, at):
                at += len(escape)
                if at < n and source[at] == "(":
                    at = interpolation_end(at)
                else:
                    at += 1
            elif quote == '"' and source[at] == "\n":
                return at  # an unfinished literal ends with its line
            else:
                at += 1
        return n

    def interpolation_end(at: int) -> int:
        depth = 0
        while at < n:
            if source[at] == '"':
                at = string_end(at)
                continue
            depth += (source[at] == "(") - (source[at] == ")")
            at += 1
            if depth == 0:
                return at
        return n

    while i < n:
        two = source[i : i + 2]
        if two == "//":
            end = source.find("\n", i)
            end = n if end < 0 else end
            wipe(i, end)
        elif two == "/*":
            depth, end = 1, i + 2
            while depth and end < n:
                pair = source[end : end + 2]
                step = 2 if pair in ("/*", "*/") else 1
                depth += (pair == "/*") - (pair == "*/")
                end += step
            wipe(i, end)
        elif source[i] == '"' or (source[i] == "#" and source[i:].lstrip("#")[:1] == '"' and source[i + 1] in '#"'):
            end = string_end(i)
            wipe(i + 1, end - 1)
            out[i] = '"'
            if end - 1 > i:
                out[min(end, n) - 1] = '"'
        else:
            i += 1
            continue
        i = max(end, i + 1)
    return "".join(out)


def matching(text: str, at: int) -> int:
    """The offset of the bracket that closes the one at `at`, or -1. `text` is blanked."""
    depth = 0
    for i in range(at, len(text)):
        if text[i] in "([{":
            depth += 1
        elif text[i] in ")]}":
            depth -= 1
            if depth == 0:
                return i
    return -1


def split_top(text: str, separator: str = ",") -> list[tuple[int, int]]:
    """The (start, end) of each part of `text` between separators outside any bracket."""
    parts, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == separator and depth == 0:
            parts.append((start, i))
            start = i + 1
    parts.append((start, len(text)))
    return parts


def line_of(source: str, at: int) -> int:
    return source.count("\n", 0, at) + 1
