export ANTHROPIC_BASE_URL=http://127.0.0.1:8078 ANTHROPIC_API_KEY=sk-ant-demo-000000000000000000000000000000000000
uno() {
  { echo "== ambiente"; env | grep -E "DUCKTERM|ZDOTDIR|^PATH"; echo "== claude"; whence -v claude; functions claude; echo "== hermes"; whence -v hermes; functions hermes
  echo "== lista"; "$DUCKTERM_BIN" --agent list
  echo "== claude -p"; claude -p ciao --allowedTools mcp__duckterm__run_command </dev/null; } > ~/uno.txt 2>&1
}
due() { { echo "== hermes"; hermes --version; hermes -z ciao </dev/null; echo "== mcp"; hermes mcp list; hermes mcp test duckterm; } > ~/due.txt 2>&1; }
tre() { hermes }
