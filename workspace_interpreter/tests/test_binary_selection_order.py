"""A reload keeps the order in which elements were chosen (SELECTION.md)."""

from __future__ import annotations

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
JAS_DIR = os.path.join(ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from document.document import Document, ElementSelection, Selection
from geometry.binary import binary_to_document, document_to_binary


def test_binary_keeps_the_order_of_the_selection():
    chosen = Selection([ElementSelection.all((0, 2)), ElementSelection.partial((0, 0), [3, 1]),
                        ElementSelection.all((0, 1))])
    back = binary_to_document(document_to_binary(Document(selection=chosen))).selection
    assert back == chosen
    assert [es.path for es in back] == [(0, 2), (0, 0), (0, 1)]
