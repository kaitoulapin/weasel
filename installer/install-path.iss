{ System PATH is shared by all users. Store an ownership marker separately
  from the 32-bit registration key removed by the native TSF uninstaller. }
const
  PathEnvironmentKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  PathOwnerKey = 'Software\Rime\Weasel\Installer';
  PathOwnerValue = 'OwnedPathEntry';

function PathFileAttributes(const Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function ExpandPathVariables(const Source: String; Dest: String; Size: Cardinal): Cardinal;
  external 'ExpandEnvironmentStringsW@kernel32.dll stdcall';
function LongPathName(const Source: String; Dest: String; Size: Cardinal): Cardinal;
  external 'GetLongPathNameW@kernel32.dll stdcall';

function NormalizePathEntry(const Entry: String): String;
var
  Buffer: String;
  Count: Cardinal;
begin
  Result := Trim(Entry);
  if (Length(Result) >= 2) and (Result[1] = '"') and
     (Result[Length(Result)] = '"') then
    Result := Copy(Result, 2, Length(Result) - 2);
  if Result = '' then Exit;
  SetLength(Buffer, 32768);
  Count := ExpandPathVariables(Result, Buffer, Length(Buffer));
  if (Count > 0) and (Count <= Length(Buffer)) then begin
    SetLength(Buffer, Count - 1);
    Result := Buffer;
  end;
  StringChangeEx(Result, '/', '\', True);
  Result := RemoveBackslashUnlessRoot(Result);
  { Resolve long/short spellings only for existing, absolute paths. Never
    resolve a relative PATH entry against the installer's working directory. }
  if (Length(Result) >= 3) and (Result[2] = ':') and (Result[3] = '\') then begin
    SetLength(Buffer, 32768);
    Count := LongPathName(Result, Buffer, Length(Buffer));
    if (Count > 0) and (Count < Length(Buffer)) then begin
      SetLength(Buffer, Count);
      Result := RemoveBackslashUnlessRoot(Buffer);
    end;
  end;
end;

{ Return the last matching entry's one-based start/length; do not rebuild the
  string from normalized entries, which would alter unrelated PATH values. }
function FindPathEntry(const Path, Target: String; Exact: Boolean;
                       var Start, Count: Integer): Boolean;
var
  I, First: Integer;
  Entry, Needle, Terminated: String;
begin
  Result := False;
  Start := 0;
  Count := 0;
  if Target = '' then Exit;
  if Exact then Needle := Target else Needle := NormalizePathEntry(Target);
  First := 1;
  Terminated := Path + ';';
  for I := 1 to Length(Terminated) do begin
    if Terminated[I] = ';' then begin
      Entry := Copy(Path, First, I - First);
      if not Exact then Entry := NormalizePathEntry(Entry);
      if (Exact and (Entry = Needle)) or
         (not Exact and (CompareText(Entry, Needle) = 0)) then begin
        Result := True;
        Start := First;
        Count := I - First;
      end;
      First := I + 1;
    end;
  end;
end;

function PathWithEntry(const Path, Entry: String): String;
begin
  if Path = '' then Result := Entry else Result := Path + ';' + Entry;
end;

function PathWithoutOwnedEntry(const Path, Entry: String): String;
var
  Start, Count: Integer;
begin
  Result := Path;
  if not FindPathEntry(Path, Entry, True, Start, Count) then Exit;
  if Start > 1 then begin
    Start := Start - 1;
    Count := Count + 1;
  end else if Start + Count <= Length(Path) then
    Count := Count + 1;
  Delete(Result, Start, Count);
end;

function StandardPathDirectory(const Root: String): Boolean;
var
  Directory, Parent, ProgramFiles, Leaf: String;
  Attributes: Cardinal;
begin
  Result := False;
  { Do not expose a custom or user-writable location through system PATH.
    Only the stock Program Files/Rime/weasel-* layout is permitted, and
    existing directories must not be junctions or other reparse points. }
  if (Pos(';', Root) <> 0) or (Pos('"', Root) <> 0) or
     (Pos('%', Root) <> 0) then Exit;
  Directory := RemoveBackslashUnlessRoot(ExpandFileName(Root));
  if CompareText(Directory, RemoveBackslashUnlessRoot(Root)) <> 0 then Exit;
  ProgramFiles := RemoveBackslashUnlessRoot(ExpandConstant('{autopf}'));
  Parent := AddBackslash(ProgramFiles) + 'Rime';
  Leaf := ExtractFileName(Directory);
  if (CompareText(ExtractFileDir(Directory), Parent) <> 0) or
     (CompareText(Copy(Leaf, 1, 7), 'weasel-') <> 0) or
     (Length(Leaf) <= 7) then Exit;
  Attributes := PathFileAttributes(ProgramFiles);
  if (Attributes = $FFFFFFFF) or ((Attributes and $400) <> 0) then Exit;
  Attributes := PathFileAttributes(Parent);
  if (Attributes <> $FFFFFFFF) and
     (((Attributes and $400) <> 0) or ((Attributes and $10) = 0)) then Exit;
  Attributes := PathFileAttributes(Directory);
  if (Attributes <> $FFFFFFFF) and
     (((Attributes and $400) <> 0) or ((Attributes and $10) = 0)) then Exit;
  Result := True;
end;

function ReadMachinePath(var Path: String): Boolean;
begin
  Path := '';
  Result := RegQueryStringValue(HKLM64, PathEnvironmentKey, 'Path', Path) or
            not RegValueExists(HKLM64, PathEnvironmentKey, 'Path');
end;

function WriteMachinePath(const Path: String): Boolean;
begin
  { RegWriteStringValue preserves an existing REG_EXPAND_SZ type; when
    creating a previously absent PATH use REG_EXPAND_SZ explicitly. }
  if RegValueExists(HKLM64, PathEnvironmentKey, 'Path') then
    Result := RegWriteStringValue(HKLM64, PathEnvironmentKey, 'Path', Path)
  else
    Result := RegWriteExpandStringValue(HKLM64, PathEnvironmentKey, 'Path', Path);
end;

function RemoveOwnedPath(const Root: String): Boolean;
var
  Owned, Path, Updated: String;
begin
  Result := True;
  if not RegQueryStringValue(HKLM64, PathOwnerKey, PathOwnerValue, Owned) then Exit;
  { Never remove another installation's or a manually supplied directory. }
  if CompareText(Owned, RemoveBackslashUnlessRoot(Root)) <> 0 then Exit;
  Result := ReadMachinePath(Path);
  if not Result then Exit;
  Updated := PathWithoutOwnedEntry(Path, Owned);
  if Updated <> Path then begin
    Result := WriteMachinePath(Updated);
    if not Result then Exit;
    Log('Removed installer-owned PATH entry: ' + Owned);
  end;
  Result := RegDeleteValue(HKLM64, PathOwnerKey, PathOwnerValue);
  RegDeleteKeyIfEmpty(HKLM64, PathOwnerKey);
end;

function AddOwnedPath(const Root: String): Boolean;
var
  Path, Entry, Owned, Updated: String;
  Start, Count: Integer;
begin
  Result := False;
  if not StandardPathDirectory(Root) or not DirExists(Root) then Exit;
  Entry := RemoveBackslashUnlessRoot(Root);
  if not ReadMachinePath(Path) then Exit;
  if FindPathEntry(Path, Entry, False, Start, Count) then begin
    { A user-created entry is not ours, even if it points to the same place.
      If our exact spelling was edited, relinquish ownership. }
    if RegQueryStringValue(HKLM64, PathOwnerKey, PathOwnerValue, Owned) and
       (CompareText(Owned, Entry) = 0) and
       not FindPathEntry(Path, Owned, True, Start, Count) then
      RegDeleteValue(HKLM64, PathOwnerKey, PathOwnerValue);
    Result := True;
    Exit;
  end;
  Updated := PathWithEntry(Path, Entry);
  if Length(Updated) >= 32767 then Exit;
  if not RegWriteStringValue(HKLM64, PathOwnerKey, PathOwnerValue, Entry) then Exit;
  Result := WriteMachinePath(Updated);
  if not Result then begin
    RegDeleteValue(HKLM64, PathOwnerKey, PathOwnerValue);
    Exit;
  end;
  Log('Added installer-owned PATH entry: ' + Entry);
end;
