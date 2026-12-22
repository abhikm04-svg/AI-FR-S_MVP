from backend.core.config import Settings


def test_the_gemini_model_has_a_default_and_can_be_chosen(monkeypatch):
    monkeypatch.setenv("GEMINI_API_KEY", "k")
    monkeypatch.delenv("GEMINI_MODEL", raising=False)
    assert Settings(_env_file=None).gemini_model == "gemini-2.5-flash"

    monkeypatch.setenv("GEMINI_MODEL", "another-model")
    assert Settings(_env_file=None).gemini_model == "another-model"
