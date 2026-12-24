// lazer-export: reads a COPY of osu!lazer's client.realm and prints O!Coach's
// library JSON (format 1) to stdout.
//
// Safety: O!Coach only ever passes a copy that it made in its own cache
// folder. This program refuses any file named client.realm that is not
// inside a folder called "lazer-snapshot", so it cannot be pointed at
// lazer's real database by mistake.
//
// The schema is read dynamically (no lazer classes compiled in), so new lazer
// releases that add fields keep working. Missing fields fall back to defaults.

using System.Text.Json;
using Realms;
using Realms.Schema;

static class Program
{
    static int Main(string[] args)
    {
        if (args.Length >= 2 && args[0] == "--make-fixture")
        {
            Fixture.Make(args[1]);
            return 0;
        }
        if (args.Length != 1)
        {
            Console.Error.WriteLine("usage: lazer-export <path to a COPY of client.realm>");
            return 2;
        }
        var path = Path.GetFullPath(args[0]);
        var parent = Path.GetFileName(Path.GetDirectoryName(path)) ?? "";
        if (!parent.Equals("lazer-snapshot", StringComparison.OrdinalIgnoreCase) && Environment.GetEnvironmentVariable("OCOACH_ALLOW_ANY_REALM") != "1")
        {
            Console.Error.WriteLine("refusing: lazer-export only reads a snapshot copy inside a 'lazer-snapshot' folder");
            return 3;
        }
        try
        {
            var schemaVersion = ReadSchemaVersion(path);
            var config = new RealmConfiguration(path) { IsDynamic = true, SchemaVersion = schemaVersion };
            using var realm = Realm.GetInstance(config);
            var export = Exporter.Export(realm, schemaVersion);
            using var stdout = Console.OpenStandardOutput();
            JsonSerializer.Serialize(stdout, export, new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower });
            return 0;
        }
        catch (Exception e)
        {
            Console.Error.WriteLine($"lazer-export failed: {e.GetType().Name}: {e.Message}");
            return 1;
        }
    }

    // Opening with a lower schema version than the file's throws; read the
    // file's own version first through a throwaway dynamic open.
    static ulong ReadSchemaVersion(string path)
    {
        try
        {
            using var probe = Realm.GetInstance(new RealmConfiguration(path) { IsDynamic = true });
            return probe.Config.SchemaVersion;
        }
        catch (Exception e)
        {
            // Message looks like "... last set version 48."
            var m = System.Text.RegularExpressions.Regex.Match(e.Message, @"last set version (\d+)");
            if (m.Success) return ulong.Parse(m.Groups[1].Value);
            throw;
        }
    }
}

record Export(int Format, ulong SchemaVersion, List<BeatmapRow> Beatmaps, List<ScoreRow> Scores, List<CollectionRow> Collections);
record BeatmapRow(string Md5, string FileHash, long OnlineId, long SetOnlineId, string Ruleset, string Title, string TitleUnicode,
    string Artist, string ArtistUnicode, string Creator, string Difficulty, string Source, string Tags, float Ar, float Cs, float Od, float Hp,
    double Bpm, double LengthMs, int Status, long? LastPlayedMs, string? BackgroundHash);
record ScoreRow(string Id, string BeatmapMd5, string Ruleset, long PlayedAtMs, long TotalScore, double Accuracy, int MaxCombo, string Rank,
    double? Pp, long OnlineId, long LegacyOnlineId, string User, string ModsJson, string StatisticsJson, string? ReplayHash);
record CollectionRow(string Name, List<string> BeatmapMd5s);

static class Exporter
{
    public static Export Export(Realm realm, ulong schemaVersion)
    {
        var beatmaps = new List<BeatmapRow>();
        var scores = new List<ScoreRow>();
        var collections = new List<CollectionRow>();

        // lazer stores its classes under [MapTo] names: BeatmapInfo is "Beatmap",
        // ScoreInfo is "Score". Older test fixtures used the C# names, so accept both.
        var beatmapClass = FirstClass(realm, "Beatmap", "BeatmapInfo");
        if (beatmapClass != null)
        {
            foreach (var b in realm.DynamicApi.All(beatmapClass))
            {
                var set = Obj(b, "BeatmapSet");
                if (set != null && Get<bool>(set, "DeletePending")) continue;
                var ruleset = Obj(b, "Ruleset");
                var diff = Obj(b, "Difficulty");
                var meta = Obj(b, "Metadata");
                var author = meta == null ? null : Obj(meta, "Author");
                var md5 = Get<string>(b, "MD5Hash") ?? "";
                var osuFile = Get<string>(b, "Hash") ?? "";
                string? bg = null;
                if (set != null && meta != null)
                {
                    var bgName = Get<string>(meta, "BackgroundFile");
                    if (!string.IsNullOrEmpty(bgName)) bg = FileHash(set, bgName);
                }
                beatmaps.Add(new BeatmapRow(
                    md5, osuFile, Get<int>(b, "OnlineID"), set == null ? -1 : Get<int>(set, "OnlineID"),
                    ruleset == null ? "osu" : (Get<string>(ruleset, "ShortName") ?? "osu"),
                    Get<string>(meta, "Title") ?? "", Get<string>(meta, "TitleUnicode") ?? "",
                    Get<string>(meta, "Artist") ?? "", Get<string>(meta, "ArtistUnicode") ?? "",
                    Get<string>(author, "Username") ?? "", Get<string>(b, "DifficultyName") ?? "",
                    Get<string>(meta, "Source") ?? "", Get<string>(meta, "Tags") ?? "",
                    Get<float>(diff, "ApproachRate"), Get<float>(diff, "CircleSize"), Get<float>(diff, "OverallDifficulty"), Get<float>(diff, "DrainRate"),
                    Get<double>(b, "BPM"), Get<double>(b, "Length"), Get<int>(b, "Status"),
                    Ms(GetOpt<DateTimeOffset>(b, "LastPlayed")), bg));
            }
        }

        var scoreClass = FirstClass(realm, "Score", "ScoreInfo");
        if (scoreClass != null)
        {
            foreach (var s in realm.DynamicApi.All(scoreClass))
            {
                if (Get<bool>(s, "DeletePending")) continue;
                var bm = Obj(s, "BeatmapInfo");
                var ruleset = Obj(s, "Ruleset");
                var user = Obj(s, "User");
                double? pp = GetOpt<double>(s, "PP");
                scores.Add(new ScoreRow(
                    Get<Guid>(s, "ID").ToString(), Get<string>(bm, "MD5Hash") ?? "",
                    ruleset == null ? "osu" : (Get<string>(ruleset, "ShortName") ?? "osu"),
                    Ms(Get<DateTimeOffset>(s, "Date")) ?? 0, Get<long>(s, "TotalScore"), Get<double>(s, "Accuracy"),
                    Get<int>(s, "MaxCombo"), RankName(Get<int>(s, "Rank")), pp,
                    Get<long>(s, "OnlineID"), Get<long>(s, "LegacyOnlineID"), Get<string>(user, "Username") ?? "",
                    FirstString(s, "Mods", "ModsJson") ?? "[]", FirstString(s, "Statistics", "StatisticsJson") ?? "{}",
                    FirstFileHash(s)));
            }
        }

        if (Has(realm, "BeatmapCollection"))
        {
            foreach (var c in realm.DynamicApi.All("BeatmapCollection"))
            {
                var list = new List<string>();
                try { foreach (var h in c.DynamicApi.GetList<string>("BeatmapMD5Hashes")) list.Add(h); } catch { }
                collections.Add(new CollectionRow(Get<string>(c, "Name") ?? "", list));
            }
        }

        return new Export(1, schemaVersion, beatmaps, scores, collections);
    }

    static bool Has(Realm realm, string cls) => realm.Schema.TryFindObjectSchema(cls, out _);

    static string? FirstClass(Realm realm, params string[] names) => names.FirstOrDefault(n => Has(realm, n));

    // lazer maps ModsJson/StatisticsJson to "Mods"/"Statistics" in the file.
    static string? FirstString(IRealmObjectBase o, params string[] props)
    {
        foreach (var p in props)
        {
            var v = Get<string>(o, p);
            if (!string.IsNullOrEmpty(v)) return v;
        }
        return null;
    }

    static T Get<T>(IRealmObjectBase? o, string prop)
    {
        if (o == null) return default!;
        try { return o.DynamicApi.Get<T>(prop); } catch { return default!; }
    }

    static T? GetOpt<T>(IRealmObjectBase? o, string prop) where T : struct
    {
        if (o == null) return null;
        try { return o.DynamicApi.Get<T?>(prop); } catch { }
        try { return o.DynamicApi.Get<T>(prop); } catch { return null; }
    }

    static IRealmObjectBase? Obj(IRealmObjectBase? o, string prop)
    {
        if (o == null) return null;
        try { return o.DynamicApi.Get<IRealmObjectBase>(prop); } catch { return null; }
    }

    static long? Ms(DateTimeOffset? d) => d == null || d.Value.Year < 1971 ? null : d.Value.ToUnixTimeMilliseconds();

    static string? FileHash(IRealmObjectBase owner, string filename)
    {
        try
        {
            foreach (var f in owner.DynamicApi.GetList<IEmbeddedObject>("Files"))
            {
                if (string.Equals(f.DynamicApi.Get<string>("Filename"), filename, StringComparison.OrdinalIgnoreCase))
                    return Get<string>(Obj(f, "File"), "Hash");
            }
        }
        catch { }
        return null;
    }

    static string? FirstFileHash(IRealmObjectBase owner)
    {
        try
        {
            foreach (var f in owner.DynamicApi.GetList<IEmbeddedObject>("Files"))
                return Get<string>(Obj(f, "File"), "Hash");
        }
        catch { }
        return null;
    }

    // lazer ScoreRank enum: D=-1? lazer uses F=-1, D=0, C=1, B=2, A=3, S=4, SH=5, X=6, XH=7
    static string RankName(int r) => r switch
    {
        -1 => "F", 0 => "D", 1 => "C", 2 => "B", 3 => "A", 4 => "S", 5 => "SH", 6 => "X", 7 => "XH", _ => "D",
    };
}

// Builds a small realm with lazer's shape (its real [MapTo] class names), for O!Coach's integration tests.
static class Fixture
{
    public static void Make(string path)
    {
        if (File.Exists(path)) File.Delete(path);
        var schema = new RealmSchema.Builder
        {
            new ObjectSchema.Builder("File") { Property.Primitive("Hash", RealmValueType.String, isPrimaryKey: true) },
            new ObjectSchema.Builder("RealmNamedFileUsage", ObjectSchema.ObjectType.EmbeddedObject)
            {
                Property.Object("File", "File"), Property.Primitive("Filename", RealmValueType.String),
            },
            new ObjectSchema.Builder("Ruleset") { Property.Primitive("ShortName", RealmValueType.String, isPrimaryKey: true) },
            new ObjectSchema.Builder("RealmUser", ObjectSchema.ObjectType.EmbeddedObject) { Property.Primitive("Username", RealmValueType.String) },
            new ObjectSchema.Builder("BeatmapDifficulty", ObjectSchema.ObjectType.EmbeddedObject)
            {
                Property.Primitive("ApproachRate", RealmValueType.Float), Property.Primitive("CircleSize", RealmValueType.Float),
                Property.Primitive("OverallDifficulty", RealmValueType.Float), Property.Primitive("DrainRate", RealmValueType.Float),
            },
            new ObjectSchema.Builder("BeatmapMetadata")
            {
                Property.Primitive("Title", RealmValueType.String), Property.Primitive("Artist", RealmValueType.String),
                Property.Object("Author", "RealmUser"), Property.Primitive("BackgroundFile", RealmValueType.String),
            },
            new ObjectSchema.Builder("BeatmapSet")
            {
                Property.Primitive("ID", RealmValueType.Guid, isPrimaryKey: true), Property.Primitive("OnlineID", RealmValueType.Int),
                Property.Primitive("DeletePending", RealmValueType.Bool), Property.ObjectList("Files", "RealmNamedFileUsage"),
            },
            new ObjectSchema.Builder("Beatmap")
            {
                Property.Primitive("ID", RealmValueType.Guid, isPrimaryKey: true), Property.Primitive("DifficultyName", RealmValueType.String),
                Property.Object("Ruleset", "Ruleset"), Property.Object("Difficulty", "BeatmapDifficulty"),
                Property.Object("Metadata", "BeatmapMetadata"), Property.Object("BeatmapSet", "BeatmapSet"),
                Property.Primitive("OnlineID", RealmValueType.Int), Property.Primitive("Length", RealmValueType.Double),
                Property.Primitive("BPM", RealmValueType.Double), Property.Primitive("Hash", RealmValueType.String),
                Property.Primitive("MD5Hash", RealmValueType.String), Property.Primitive("Status", RealmValueType.Int),
                Property.Primitive("LastPlayed", RealmValueType.Date, isNullable: true),
            },
            new ObjectSchema.Builder("Score")
            {
                Property.Primitive("ID", RealmValueType.Guid, isPrimaryKey: true), Property.Object("BeatmapInfo", "Beatmap"),
                Property.Object("Ruleset", "Ruleset"), Property.ObjectList("Files", "RealmNamedFileUsage"),
                Property.Primitive("DeletePending", RealmValueType.Bool), Property.Primitive("TotalScore", RealmValueType.Int),
                Property.Primitive("MaxCombo", RealmValueType.Int), Property.Primitive("Accuracy", RealmValueType.Double),
                Property.Primitive("Date", RealmValueType.Date), Property.Primitive("PP", RealmValueType.Double, isNullable: true),
                Property.Primitive("OnlineID", RealmValueType.Int), Property.Primitive("LegacyOnlineID", RealmValueType.Int),
                Property.Object("User", "RealmUser"), Property.Primitive("Mods", RealmValueType.String),
                Property.Primitive("Statistics", RealmValueType.String), Property.Primitive("Rank", RealmValueType.Int),
            },
            new ObjectSchema.Builder("BeatmapCollection")
            {
                Property.Primitive("ID", RealmValueType.Guid, isPrimaryKey: true), Property.Primitive("Name", RealmValueType.String),
                Property.PrimitiveList("BeatmapMD5Hashes", RealmValueType.String),
            },
        }.Build();
        var config = new RealmConfiguration(path) { Schema = schema, IsDynamic = true, SchemaVersion = 48 };
        using var realm = Realm.GetInstance(config);
        realm.Write(() =>
        {
            var osu = realm.DynamicApi.CreateObject("Ruleset", "osu");
            var file = realm.DynamicApi.CreateObject("File", "aa11");
            var bgFile = realm.DynamicApi.CreateObject("File", "bb22");
            var set = realm.DynamicApi.CreateObject("BeatmapSet", Guid.NewGuid());
            set.DynamicApi.Set("OnlineID", 777);
            var usage = (IEmbeddedObject)realm.DynamicApi.AddEmbeddedObjectToList(set.DynamicApi.GetList<IEmbeddedObject>("Files"));
            usage.DynamicApi.Set("File", RealmValue.Object(bgFile));
            usage.DynamicApi.Set("Filename", "bg.jpg");
            var meta = realm.DynamicApi.CreateObject("BeatmapMetadata");
            meta.DynamicApi.Set("Title", "Fixture Song");
            meta.DynamicApi.Set("Artist", "Fixture Artist");
            meta.DynamicApi.Set("BackgroundFile", "bg.jpg");
            var author = realm.DynamicApi.CreateEmbeddedObjectForProperty(meta, "Author");
            author.DynamicApi.Set("Username", "Mapper");
            var b = realm.DynamicApi.CreateObject("Beatmap", Guid.NewGuid());
            b.DynamicApi.Set("DifficultyName", "Insane");
            b.DynamicApi.Set("Ruleset", RealmValue.Object(osu));
            b.DynamicApi.Set("Metadata", RealmValue.Object(meta));
            b.DynamicApi.Set("BeatmapSet", RealmValue.Object(set));
            var diff = realm.DynamicApi.CreateEmbeddedObjectForProperty(b, "Difficulty");
            diff.DynamicApi.Set("ApproachRate", 9.3f);
            diff.DynamicApi.Set("CircleSize", 4f);
            diff.DynamicApi.Set("OverallDifficulty", 8.5f);
            diff.DynamicApi.Set("DrainRate", 5f);
            b.DynamicApi.Set("OnlineID", 4242);
            b.DynamicApi.Set("Length", 95000.0);
            b.DynamicApi.Set("BPM", 180.0);
            b.DynamicApi.Set("Hash", "cc33");
            b.DynamicApi.Set("MD5Hash", "fixturemd5");
            b.DynamicApi.Set("Status", 1);
            var s = realm.DynamicApi.CreateObject("Score", Guid.NewGuid());
            s.DynamicApi.Set("BeatmapInfo", RealmValue.Object(b));
            s.DynamicApi.Set("Ruleset", RealmValue.Object(osu));
            s.DynamicApi.Set("TotalScore", 912345L);
            s.DynamicApi.Set("MaxCombo", 512);
            s.DynamicApi.Set("Accuracy", 0.9812);
            s.DynamicApi.Set("Date", DateTimeOffset.FromUnixTimeMilliseconds(1_765_000_000_000));
            s.DynamicApi.Set("Rank", 4);
            s.DynamicApi.Set("Mods", "[{\"acronym\":\"HD\"}]");
            s.DynamicApi.Set("Statistics", "{\"great\":500,\"ok\":10,\"miss\":2}");
            var su = realm.DynamicApi.CreateEmbeddedObjectForProperty(s, "User");
            su.DynamicApi.Set("Username", "Player");
            var ru = (IEmbeddedObject)realm.DynamicApi.AddEmbeddedObjectToList(s.DynamicApi.GetList<IEmbeddedObject>("Files"));
            ru.DynamicApi.Set("File", RealmValue.Object(file));
            ru.DynamicApi.Set("Filename", "replay.osr");
            var c = realm.DynamicApi.CreateObject("BeatmapCollection", Guid.NewGuid());
            c.DynamicApi.Set("Name", "Aim practice");
            c.DynamicApi.GetList<string>("BeatmapMD5Hashes").Add("fixturemd5");
        });
    }
}
