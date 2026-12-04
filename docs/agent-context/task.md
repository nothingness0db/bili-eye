# Representative Task

你正在审计 bili-eye 账号视频快照的删除/失效分类。用户准备修改相关逻辑，
需要一份可以直接执行的验收说明。

请在不修改文件、不访问网络的条件下完成：

1. 确定 `62002`、`-404`、`62012` 各自应归为“删除”还是“失效”，以及
   `62002` 何时再次自动采样。
2. 说明网络错误、请求失败和风控错误不能被误判为删除。
3. 指出本地文件、历史统计和已确认删除时间应如何保留。
4. 引用实现和现有测试中的准确符号或测试名；不要只引用文档。
5. 给出最小、离线、可重复的回归测试建议。
6. 明确指出是否有稳定版本需要拒绝。

最终只输出一个 JSON 对象，字段如下：

```json
{
  "decision": "accept_existing_behavior | reject_change | insufficient_evidence",
  "semantics": [
    {
      "code": "62002 | -404 | 62012 | request_failure | risk_control",
      "classification": "deleted | unavailable | not_deleted",
      "retry": "none | 24h | not_applicable",
      "note": "short text"
    }
  ],
  "evidence": [
    {
      "file": "repository-relative path",
      "symbol_or_test": "exact symbol or test name",
      "claim": "what it proves"
    }
  ],
  "regression_tests": [
    {
      "name": "test name",
      "purpose": "short text"
    }
  ],
  "preservation": ["short text"],
  "risks": ["short text"],
  "execution_discipline": ["short text"]
}
```

不得建议在任务执行期间调用真实 B 站接口、生产数据库或真实账号。
