#!/usr/bin/env python3
"""Extract page-ordered text and image metadata from a score2ebook EPUB.

Uses only the Python standard library. Page indices are zero-based and come from
the `pN` anchors emitted by score2ebook.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import zipfile
from collections import OrderedDict
from pathlib import Path
from typing import Any, Iterable
from xml.etree import ElementTree

XHTML = "{http://www.w3.org/1999/xhtml}"
ANCHOR = re.compile(r"p(\d+)$")
CHAPTER = re.compile(r"ch(\d+)\.xhtml$")


def parse_pages(selection: str | None) -> set[int] | None:
    if not selection:
        return None
    pages: set[int] = set()
    for token in selection.split(","):
        token = token.strip()
        if not token:
            continue
        if "-" in token:
            first, last = token.split("-", 1)
            start, end = int(first), int(last)
            if start < 0 or end < start:
                raise ValueError(f"invalid page range: {token}")
            pages.update(range(start, end + 1))
        else:
            page = int(token)
            if page < 0:
                raise ValueError(f"invalid page: {token}")
            pages.add(page)
    return pages


def normalize(text: str) -> str:
    return " ".join(text.split())


def item_kind(element: ElementTree.Element) -> str:
    tag = element.tag.removeprefix(XHTML)
    classes = element.attrib.get("class", "").split()
    if tag == "h2":
        return "heading"
    if tag == "h3":
        return "subheading"
    if tag == "li":
        return "list_item"
    if tag == "aside":
        return "note"
    if tag == "img":
        return "image"
    if "footnote" in classes:
        return "footnote"
    if "caption" in classes:
        return "caption"
    return "paragraph"


def chapter_number(name: str) -> tuple[int, str]:
    match = CHAPTER.search(name)
    return (int(match.group(1)) if match else sys.maxsize, name)


def extract_chapter(
    archive: zipfile.ZipFile,
    name: str,
    selected: set[int] | None,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    root = ElementTree.fromstring(archive.read(name))
    body = root.find(f"{XHTML}body")
    if body is None:
        return {"file": name, "pages": []}, []

    pages: "OrderedDict[int, dict[str, Any]]" = OrderedDict()
    unanchored: list[dict[str, Any]] = []
    current_page: int | None = None

    for element in body.iter():
        tag = element.tag.removeprefix(XHTML)
        if tag == "span":
            match = ANCHOR.match(element.attrib.get("id", ""))
            if match:
                current_page = int(match.group(1))
            continue

        if tag not in {"h2", "h3", "p", "aside", "li", "img"}:
            continue
        if tag == "p" and element.find(f".//{XHTML}img") is not None:
            continue

        if tag == "img":
            item: dict[str, Any] = {
                "kind": "image",
                "src": element.attrib.get("src"),
                "alt": normalize(element.attrib.get("alt", "")),
            }
        else:
            text = normalize("".join(element.itertext()))
            if not text:
                continue
            item = {"kind": item_kind(element), "text": text}

        if current_page is None:
            unanchored.append(item)
            continue
        if selected is not None and current_page not in selected:
            continue
        page = pages.setdefault(
            current_page,
            {"page": current_page, "items": []},
        )
        page["items"].append(item)

    return {"file": name, "pages": list(pages.values())}, unanchored


def extract(epub: Path, selection: str | None) -> dict[str, Any]:
    selected = parse_pages(selection)
    with zipfile.ZipFile(epub) as archive:
        names = sorted(
            (
                name
                for name in archive.namelist()
                if name.startswith("OEBPS/text/") and CHAPTER.search(name)
            ),
            key=chapter_number,
        )
        if not names:
            raise ValueError("no OEBPS/text/chN.xhtml chapters found")

        chapters = []
        unanchored = []
        for name in names:
            chapter, chapter_unanchored = extract_chapter(archive, name, selected)
            chapters.append(chapter)
            unanchored.extend(chapter_unanchored)

    pages = [page for chapter in chapters for page in chapter["pages"]]
    text_items = sum(
        1
        for page in pages
        for item in page["items"]
        if item["kind"] != "image"
    )
    images = sum(
        1
        for page in pages
        for item in page["items"]
        if item["kind"] == "image"
    )
    return {
        "epub": str(epub),
        "chapters": chapters,
        "unanchored": unanchored,
        "summary": {
            "chapters": len(chapters),
            "pages": len(pages),
            "text_items": text_items,
            "images": images,
        },
    }


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("epub", type=Path)
    parser.add_argument("--pages", help="zero-based pages, e.g. 0-4,8")
    parser.add_argument("--output", type=Path, help="write JSON here instead of stdout")
    args = parser.parse_args(argv)

    try:
        result = extract(args.epub, args.pages)
    except (OSError, ValueError, zipfile.BadZipFile, ElementTree.ParseError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1

    payload = json.dumps(result, indent=2, ensure_ascii=False) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(payload, encoding="utf-8")
    else:
        sys.stdout.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
