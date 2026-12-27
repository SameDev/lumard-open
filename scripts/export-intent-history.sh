#!/usr/bin/env bash
set -euo pipefail

db="${LUMARD_DB:-$(ls "$HOME"/.local/share/lumard/*.db | head -1)}"
out_dir="${LUMARD_TRAINING_DIR:-$HOME/.local/share/lumard/training}"
out="$out_dir/intents-history.jsonl"

umask 077
mkdir -p "$out_dir"

sqlite3 -readonly -json "$db" "
WITH turns AS (
  SELECT m.id, m.session_id, s.channel, m.content AS text, m.created_at,
    (SELECT group_concat(t.tool_name)
       FROM tool_calls t
      WHERE t.session_id = m.session_id
        AND t.started_at >= m.created_at
        AND t.started_at < COALESCE((SELECT MIN(m2.created_at) FROM messages m2
                                      WHERE m2.session_id = m.session_id AND m2.role = 'user' AND m2.created_at > m.created_at), '9999')
        AND t.tool_name <> 'project.get_context') AS tools
    FROM messages m JOIN sessions s ON s.id = m.session_id
   WHERE m.role = 'user' AND s.channel <> 'system' AND m.content NOT LIKE 'Leia a saída do terminal %'
)
SELECT id AS messageId, session_id AS sessionId, channel, text, created_at AS createdAt, tools,
  CASE
    WHEN tools LIKE '%media.play_track%' THEN 'play_track'
    WHEN tools LIKE '%media.play_playlist%' THEN 'play_playlist'
    WHEN tools LIKE '%media.control%' THEN 'media_control'
    WHEN tools LIKE '%desktop.open_app%' THEN 'open_app'
    WHEN tools IS NOT NULL THEN 'agent'
    ELSE 'chat'
  END AS label,
  'tool_call' AS labelSource, 'pending' AS reviewStatus
FROM turns ORDER BY created_at;" | python3 -I -c '
import json, sys
rows = json.load(sys.stdin)
with open(sys.argv[1], "w", encoding="utf-8") as f:
    for row in rows:
        f.write(json.dumps(row, ensure_ascii=False) + "\n")
print(len(rows), "frases ->", sys.argv[1])
' "$out"
