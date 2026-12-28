using System;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;

var d=JsonDocument.Parse(Environment.GetEnvironmentVariable("SG_PATTERN")!).RootElement;
var flags=d.GetProperty("flags").GetString();
var pattern=d.GetProperty("pattern").GetString();
var rx=new Regex((flags==""?"":"(?"+flags+")")+pattern,RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(250));
var text=d.GetProperty("sample").GetString()!;
var matches=rx.Matches(text).Take(9).Select(m=>m.Groups.Cast<Group>().Take(12).Select(
    g=>g.Success?new int[]{g.Index,g.Index+g.Length}:null).ToArray()).ToArray();
var rep=d.GetProperty("replacement").GetString();
string replacement=rep!=null&&matches.Length<=8?rx.Replace(text,rep):null;
Console.Write(JsonSerializer.Serialize(new {unit="UTF-16 code units",matches,replacement}));
