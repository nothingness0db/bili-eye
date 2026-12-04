# Judge Instrument Fallback

The pre-registered judge model was `glm-5.3`.

Before any judge score file was written, `glm-5.3` returned an empty assistant
message for the complete anonymized judge prompt. Retrying without JSON mode
and with a larger output budget produced the same result.

No sample answer changed. No judge score existed to unbias or overwrite.

The fallback judge is `deepseek-v4-pro`, which is different from the executor
model `deepseek-v4.1-flash`. It receives the same anonymized prompt and fixed
rubric. Every judge record stores both the pre-registered model and the
effective fallback model.
