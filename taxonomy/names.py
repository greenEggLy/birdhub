"""Build-time only. The dictionary and its pronunciation rules never run at query time."""

import re
from functools import lru_cache

from pypinyin import lazy_pinyin

from .search import normalize


def split_zh(text):
    # eBird sometimes places regional names in parentheses or joins lumped taxa with '/'.
    return [item for item in re.split(r"[\s()/（）]+", text.strip()) if item]


@lru_cache(maxsize=24000)
def base_reading(text):
    return tuple(lazy_pinyin(text))


def readings(text, rules, override=None):
    if override is not None:
        values = override.split()
    else:
        values = list(base_reading(text))
        for phrase, sound in rules.items():
            if phrase in text:
                for match in re.finditer(re.escape(phrase), text):
                    values[match.start() : match.end()] = sound.split()
    if len(values) != len(text) or not all(re.fullmatch("[a-z]+", x) for x in values):
        raise ValueError(f"Check reading of {text!r}: {values!r}")
    return "".join(values), "".join(x[0] for x in values)


def terms_for(name, language, rules, override=None):
    yield normalize(name), language
    if language == "zh":
        full, initials = readings(name, rules["readings"], override)
        yield full, "pinyin"
        yield initials, "initials"
        for phrase, sound in rules["alternate_readings"].items():
            if phrase in name:
                full, initials = readings(name, {**rules["readings"], phrase: sound})
                yield full, "pinyin"
                yield initials, "initials"


def preferred(row, ebird, ioc, manual):
    """Keep names with different evidence levels distinguishable in the finished DB."""
    code, scientific = row["code"], row["scientific"]
    if "zh" in manual:
        return manual["zh"], manual["source"], "manual"
    if code:
        record = ebird[code]
        if record["scientific"] != scientific:
            return split_zh(record["zh"])[0], "ebird", "code_variant"
        return split_zh(record["zh"])[0], "ebird", "code_scientific"
    if scientific in ioc:
        return ioc[scientific], "ioc", "scientific_candidate"
    return None, None, None
