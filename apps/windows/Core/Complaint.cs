using System.Text.Json.Nodes;

namespace DalyCinema.Core;

// Жалобы и блокировка: контракт — apps/web/app/api/types.ts.

public enum ComplaintReason { Spam, Abuse, Sexual, Other }
public enum ComplaintAct { Report, Block }

/// <summary>На кого жалуются или кого блокируют; в чате — ещё и на что</summary>
public sealed record Complaint(string UserId, string Name, string? RoomId = null, string? Text = null, ComplaintAct Act = ComplaintAct.Report) {
    public static string Title(ComplaintReason r) => r switch { ComplaintReason.Spam => L("Спам"), ComplaintReason.Abuse => L("Оскорбления или угрозы"), ComplaintReason.Sexual => L("Непристойное"), _ => L("Другое") };
    public JsonObject Body(ComplaintReason reason) => Wire.Filled(("userId", UserId), ("reason", reason), ("roomId", RoomId), ("text", Text));
}

public sealed record Blocked(string Id, string Name, string? AvatarUrl = null);
