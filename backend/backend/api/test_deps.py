import uuid

import pytest
from fastapi import Depends, FastAPI
from fastapi.testclient import TestClient

from backend.api.deps import get_stream_user_id, get_user_id


def _client() -> TestClient:
    app = FastAPI()

    @app.get("/who")
    def who(user_id: str = Depends(get_user_id)):
        return user_id

    @app.get("/stream-who")
    def stream_who(user_id: str = Depends(get_stream_user_id)):
        return user_id

    return TestClient(app)


def test_a_uuid_header_is_accepted():
    user = str(uuid.uuid4())
    assert _client().get("/who", headers={"X-User-Id": user}).json() == user


@pytest.mark.parametrize("bad", ["", "short", "has spaces in it", "x" * 65, "semi;colon-1234", "../../etc/passwd"])
def test_a_malformed_or_missing_header_is_a_400(bad):
    response = _client().get("/who", headers={"X-User-Id": bad})
    assert response.status_code == 400


def test_a_missing_header_is_a_400():
    assert _client().get("/who").status_code == 400


def test_the_stream_dependency_also_accepts_a_query_parameter():
    user = str(uuid.uuid4())
    assert _client().get(f"/stream-who?user_id={user}").json() == user
    assert _client().get("/stream-who?user_id=bad").status_code == 400
    assert _client().get("/stream-who").status_code == 400


def test_the_regular_dependency_ignores_the_query_parameter():
    assert _client().get(f"/who?user_id={uuid.uuid4()}").status_code == 400
