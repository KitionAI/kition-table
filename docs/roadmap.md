# Roadmap

Open work on Kition Table, in order. Each item names where its detail lives.

1. **Prove the P0 features that are partial:** `table.agent.ids`, `table.agent.premises`: each
   closes the gap its entry in `features.yaml` records. Detail in [gaps.md](gaps.md).
2. **Prove the P1 features that are partial:** `table.agent.environment`, `table.collab.live`,
   `table.records.history-kept`, `table.ai-fields`, `table.history`: `table.ai-fields` and
   `table.history` each need a command-level save and reopen case before they are `has`. Detail
   in [gaps.md](gaps.md).
3. **Keep the catalogue complete:** every new engine command joins a feature in `features.yaml`
   with a case.
