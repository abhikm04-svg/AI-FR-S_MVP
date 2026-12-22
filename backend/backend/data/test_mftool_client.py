import json
from unittest.mock import MagicMock

import pytest

from backend.data.mftool_client import RobustMftool, SchemeCatalogError


def _client_with_fake_response(body: str) -> RobustMftool:
    client = RobustMftool()
    fake_response = MagicMock()
    fake_response.text = body
    client._session = MagicMock()
    client._session.get.return_value = fake_response
    return client


def test_skips_malformed_lines_missing_fields():
    client = _client_with_fake_response(
        "100001;ISIN1;ISIN2;ABC Fund Direct Growth\n"
        "not-enough-fields;only-two\n"
        "100002;ISIN3;ISIN4;XYZ Fund Direct Growth\n"
    )
    result = client.get_scheme_codes()
    assert result == {
        "100001": "ABC Fund Direct Growth",
        "100002": "XYZ Fund Direct Growth",
    }


def test_ignores_lines_without_semicolons():
    client = _client_with_fake_response("Open Ended Schemes(Equity)\n100001;a;b;Fund A\n")
    result = client.get_scheme_codes()
    assert result == {"100001": "Fund A"}


def test_raises_on_request_failure():
    client = RobustMftool()
    client._session = MagicMock()
    client._session.get.side_effect = Exception("network down")
    with pytest.raises(SchemeCatalogError, match="network down"):
        client.get_scheme_codes()


def test_raises_on_empty_catalog():
    client = _client_with_fake_response("garbage with no semicolons\n")
    with pytest.raises(SchemeCatalogError):
        client.get_scheme_codes()


def test_rebuilds_name_from_plan_and_option_columns():
    client = _client_with_fake_response(
        "Scheme Code;ISIN Div Payout/ ISIN Growth;ISIN Div Reinvestment;Scheme Name;Plan;Option;Net Asset Value;Date\n"
        " \n"
        "Open Ended Schemes(Equity)\n"
        "135762;INF1;-;Axis Children's Fund;Direct Plan;Growth Option;31.79;18-Dec-2026\n"
        "135765;INF2;-;Axis Children's Fund;Regular Plan;IDCW Option;29.29;18-Dec-2026\n"
    )
    result = client.get_scheme_codes()
    assert result == {
        "135762": "Axis Children's Fund - Direct Plan - Growth Option",
        "135765": "Axis Children's Fund - Regular Plan - IDCW Option",
    }


def test_the_catalog_can_be_returned_as_json():
    client = _client_with_fake_response("100001;a;b;Fund A\n")
    assert json.loads(client.get_scheme_codes(as_json=True)) == {"100001": "Fund A"}
