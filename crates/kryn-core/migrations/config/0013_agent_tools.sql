-- config.db v13: the ready-made agents get the tools made since: moving and deleting a file, reading
-- a web page, the skills, the web preview. What asks before it runs still follows the level of the session.
-- Only for a preset that still has its first tools: a list the user has shortened stays as it is.
-- One exception, as nothing tells them apart: without moving and deleting only, it is taken for the
-- list of the versions that had neither.

UPDATE agents SET tools = json_insert(tools, '$[#]', 'move_file', '$[#]', 'delete_file')
WHERE preset IN ('coder', 'debugger', 'tester') AND tools IN (
    '["list_dir","read_file","search_code","edit_file","write_file","run_command","git_diff","git_commit"]',
    '["list_dir","read_file","search_code","edit_file","write_file","run_command","git_diff"]');

UPDATE agents SET tools = (
    SELECT json_group_array(tool) FROM (
        SELECT value AS tool FROM json_each(agents.tools)
        UNION ALL
        SELECT n.column1 FROM (VALUES ('web_preview'), ('web_preview_act'), ('read_web_page'), ('use_skill')) AS n
        WHERE n.column1 NOT IN (SELECT value FROM json_each(agents.tools))
          AND (n.column1 <> 'web_preview' OR agents.preset <> 'researcher')
          AND (n.column1 <> 'web_preview_act' OR agents.preset IN ('coder', 'debugger', 'tester'))))
WHERE preset IN ('planner', 'coder', 'reviewer', 'debugger', 'researcher', 'tester')
  AND NOT EXISTS (
    SELECT 1 FROM (VALUES ('list_dir'), ('read_file'), ('search_code'), ('git_diff'), ('edit_file'), ('write_file'), ('run_command')) AS first
    WHERE first.column1 NOT IN (SELECT value FROM json_each(agents.tools))
      AND (first.column1 NOT IN ('edit_file', 'write_file', 'run_command') OR agents.preset IN ('coder', 'debugger', 'tester')));

-- It said that it has no access to the internet.
UPDATE agents SET system_prompt = replace(system_prompt,
    'You have no access to the internet: say so if the answer is not in the project.',
    'If the answer is not in the project, say so; you may then read the web page that has it with read_web_page, if you have this tool, and give its address.')
WHERE preset = 'researcher';
