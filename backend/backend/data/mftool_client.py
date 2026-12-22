"""AMFI/mftool client with a defensive scheme-code parser."""
from __future__ import annotations

import json

from mftool import Mftool

LEGACY_NAME_INDEX = 3


class SchemeCatalogError(RuntimeError):
    """The AMFI scheme catalog could not be fetched or yielded no schemes."""


def _column_map(header_line: str) -> dict[str, int]:
    return {col.strip(): i for i, col in enumerate(header_line.split(";"))}


class RobustMftool(Mftool):
    def get_scheme_codes(self, as_json: bool = False):
        """Overridden to handle malformed lines in AMFI data robustly. Raises
        SchemeCatalogError on a failed request or an empty catalog instead of
        returning {} -- an empty result is indistinguishable from "AMFI has no
        schemes" and silently produces a successful-looking, empty ingestion.

        AMFI now publishes Plan and Option ("Direct Plan", "Growth Option") as
        separate columns instead of inside the scheme name, so the full name is
        rebuilt from them; the header row drives the column positions, with the
        old fixed-position layout as a fallback.
        """
        scheme_info = {}
        try:
            response = self._session.get(self._get_quote_url)
            response.raise_for_status()
            data = response.text.split("\n")
        except Exception as exc:
            raise SchemeCatalogError(f"Could not fetch AMFI scheme catalog: {exc}") from exc

        columns: dict[str, int] = {}
        for scheme_data in data:
            if ";" not in scheme_data:
                continue
            if scheme_data.startswith("Scheme Code"):
                columns = _column_map(scheme_data)
                continue
            scheme = scheme_data.split(";")
            name_idx = columns.get("Scheme Name", LEGACY_NAME_INDEX)
            if len(scheme) <= name_idx or not scheme[0].strip().isdigit():
                continue
            parts = [scheme[name_idx].strip()]
            for extra in ("Plan", "Option"):
                idx = columns.get(extra)
                if idx is not None and idx < len(scheme) and scheme[idx].strip():
                    parts.append(scheme[idx].strip())
            scheme_info[scheme[0].strip()] = " - ".join(parts)

        if not scheme_info:
            raise SchemeCatalogError("AMFI scheme catalog parsed to zero schemes")

        if as_json:
            return json.dumps(scheme_info)
        return scheme_info
