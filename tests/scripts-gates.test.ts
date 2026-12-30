import { expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const repo = resolve(import.meta.dir, '..');
const coldStart = join(repo, 'scripts', 'cold-start.ps1');
const commitMsg = join(repo, 'scripts', 'hooks', 'commit-msg.ps1');
const docCommands = join(repo, 'scripts', 'check-doc-commands.ps1');

async function runPwsh(args: string[], cwd: string) {
  const proc = Bun.spawn(['pwsh', '-NoLogo', '-NoProfile', '-File', ...args], {
    cwd,
    stdout: 'pipe',
    stderr: 'pipe',
  });
  const [out, err] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
  ]);
  return { code: await proc.exited, output: `${out}\n${err}` };
}

test('cold-start：非正数参数直接拒绝，不允许 0 轮空跑报 PASS', { timeout: 30000 }, async () => {
  for (const [flag, value, name] of [
    ['-Runs', '0', 'Runs'],
    ['-Runs', '-1', 'Runs'],
    ['-ThresholdMs', '0', 'ThresholdMs'],
    ['-TimeoutMs', '-10', 'TimeoutMs'],
  ] as const) {
    const r = await runPwsh([coldStart, flag, value], repo);
    expect(r.code).not.toBe(0);
    expect(r.output).toContain(name);
    expect(r.output).not.toContain('PASS 冷启动');
  }
});

test('commit-msg：空消息与纯注释消息被拒，且从仓库外调用合法消息仍通过', { timeout: 20000 }, async () => {
  const temp = mkdtempSync(join(tmpdir(), 'cs2-commit-msg-'));
  try {
    const empty = join(temp, 'EMPTY_MSG');
    const commentOnly = join(temp, 'COMMENT_MSG');
    const valid = join(temp, 'VALID_MSG');
    writeFileSync(empty, '');
    writeFileSync(commentOnly, '# 注释行\n# 另一行注释\n');
    writeFileSync(valid, 'feat: ci gate check\n');

    for (const file of [empty, commentOnly]) {
      const r = await runPwsh([commitMsg, '-MsgFile', file], temp);
      expect(r.code).toBe(1);
      expect(r.output).toContain('提交信息为空');
    }
    const ok = await runPwsh([commitMsg, '-MsgFile', valid], temp);
    expect(ok.code).toBe(0);
  }
  finally {
    rmSync(temp, { recursive: true, force: true });
  }
});

function makeCommandSandbox(readmeBlock: string) {
  const dir = mkdtempSync(join(tmpdir(), 'cs2-doc-cmds-'));
  mkdirSync(join(dir, '.husky'), { recursive: true });
  mkdirSync(join(dir, '.git'), { recursive: true });
  const gitConfigPath = join(dir, '.git', 'config');
  const gitConfig = '[core]\n\trepositoryformatversion = 0\n';
  writeFileSync(gitConfigPath, gitConfig);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ scripts: { hooks: 'git config core.hooksPath .husky' } }));
  writeFileSync(join(dir, 'README.md'), `# sample\n\n\`\`\`powershell\n${readmeBlock}\n\`\`\`\n`);
  return { dir, gitConfigPath, gitConfig };
}

test('docs/commands：逐条检查退出码，前序失败不被后序成功掩盖', { timeout: 20000 }, async () => {
  const s = makeCommandSandbox("bun -e 'process.exit(1)'\nbun -e 'process.exit(0)'");
  try {
    const r = await runPwsh([docCommands, '-Repo', s.dir], repo);
    expect(r.code).not.toBe(0);
    expect(r.output).toContain('第 1 行失败');
  }
  finally { rmSync(s.dir, { recursive: true, force: true }); }
});

test('docs/commands：含递归命令与 exit 1 的块不得被跳过', { timeout: 20000 }, async () => {
  for (const block of [
    'bun run verify:fast\nexit 1',
    "pwsh -NoLogo -NoProfile -Command 'see scripts/verify.ps1'\nexit 1",
  ]) {
    const s = makeCommandSandbox(block);
    try {
      const r = await runPwsh([docCommands, '-Repo', s.dir], repo);
      expect(r.code).not.toBe(0);
      expect(r.output).toContain('失败');
    }
    finally { rmSync(s.dir, { recursive: true, force: true }); }
  }
});

test('docs/commands：纯递归入口跳过；hooks 安装只读校验且不改写 .git/config', { timeout: 25000 }, async () => {
  const s = makeCommandSandbox('bun run verify\nbun run hooks');
  try {
    const r = await runPwsh([docCommands, '-Repo', s.dir], repo);
    expect(r.code).toBe(0);
    expect(r.output).toContain('只读');
    expect(readFileSync(s.gitConfigPath, 'utf8')).toBe(s.gitConfig);
  }
  finally { rmSync(s.dir, { recursive: true, force: true }); }
});
