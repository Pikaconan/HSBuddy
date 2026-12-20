import type { BnetAccount } from "../types/tracker";

// The list is reordered on every switch. Keep the same number for each saved
// account even when two regions share one email address.
export function accountLabel(account: BnetAccount, accounts: BnetAccount[], masked: boolean) {
  if (!masked) return account.displayName;
  const earlier = accounts.filter((a) =>
    a.createdAt < account.createdAt ||
    (a.createdAt === account.createdAt && a.id < account.id)
  );
  return `账号 ${earlier.length + 1}`;
}

// Never send a rendered placeholder or stale hidden fields back to storage.
export function accountFields(masked: boolean, name: string, remark: string) {
  return masked
    ? { displayName: null, remark: null }
    : { displayName: name.trim() || null, remark: remark.trim() };
}

// Native errors can include a path, an old nickname or a conflicting account.
export function maskedAccountError(message: string) {
  if (/权限不足|管理员/.test(message)) return "权限不足，请手动退出战网客户端后重试。";
  if (message.includes("已存在相同邮箱")) return "该邮箱和区服的组合已保存。";
  if (message.includes("未检测到已登录")) return "请先登录战网并勾选「保持登录状态」。";
  if (message.includes("Battle.net.exe")) return "请检查战网客户端路径。";
  return "操作失败，已隐藏详细信息。关闭脱敏后可查看错误详情。";
}
