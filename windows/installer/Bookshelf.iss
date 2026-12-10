#ifndef AppVersion
  #error Pass the version: /DAppVersion=x.y.z
#endif
#ifndef PublishDir
  #error Pass the published app's folder: /DPublishDir=...
#endif
#ifndef Channel
  #define Channel "Preview"
#endif
#if Channel == "Stable"
  #define AppName "Bookshelf"
  #define AppId "io.github.e36lewis.Bookshelf"
  #define OutputName "Bookshelf-" + AppVersion + "-setup-x64"
#elif Channel == "Preview"
  #define AppName "Bookshelf Preview"
  #define AppId "io.github.e36lewis.Bookshelf.Preview"
  #define OutputName "Bookshelf-Preview-" + AppVersion + "-setup-x64"
#else
  #error Channel must be Stable or Preview
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=e36lewis
AppPublisherURL=https://github.com/E36lewis/bookshelf
AppSupportURL=https://github.com/E36lewis/bookshelf/issues
AppCopyright=Copyright © 2026 e36lewis. Free software under the GPL 3.0 or later.
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableDirPage=yes
DisableProgramGroupPage=yes
WizardStyle=modern
SetupIconFile=..\Bookshelf\Assets\Bookshelf.ico
UninstallDisplayIcon={app}\Bookshelf.exe
UninstallDisplayName={#AppName}
AppMutex={#AppId}
CloseApplications=yes
RestartApplications=no
OutputBaseFilename={#OutputName}
Compression=lzma2/max
SolidCompression=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#PublishDir}\*"; DestDir: "{app}"; Excludes: "*.pdb"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\Bookshelf.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\Bookshelf.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Bookshelf.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Messages]
ConfirmUninstall=Remove %1 from this PC?%n%nYour journal stays: your books and summaries are kept in AppData\Local\{#AppName} in your user folder, and %1 finds them again if you install it later.

[CustomMessages]
CetSupportMissing={#AppName} needs a newer Windows update.%n%nOpen Settings › Windows Update, install the updates (restart if it asks), then run this setup again.

[Code]

const
  USER_CET_ENVIRONMENT_WIN32_PROCESS = 0;
  QUEUE_USER_APC_FLAGS_SPECIAL_USER_APC = $1;
  QUEUE_USER_APC_CALLBACK_DATA_CONTEXT = $10000;

function IsUserCetAvailableInEnvironment(UserCetEnvironment: DWORD): BOOL;
  external 'IsUserCetAvailableInEnvironment@kernel32.dll stdcall delayload';
function QueueUserAPC2(ApcRoutine: NativeUInt; Thread: NativeUInt; Data: NativeUInt; Flags: DWORD): BOOL;
  external 'QueueUserAPC2@kernel32.dll stdcall delayload';
function GetCurrentThread(): NativeUInt;
  external 'GetCurrentThread@kernel32.dll stdcall';
function GetModuleHandle(ModuleName: String): NativeUInt;
  external 'GetModuleHandleW@kernel32.dll stdcall';
function GetProcAddress(Module: NativeUInt; ProcName: AnsiString): NativeUInt;
  external 'GetProcAddress@kernel32.dll stdcall';

function CetSupportMissing(): Boolean;
var
  ShadowStacks, SpecialApcs: Boolean;
  NoOp: NativeUInt;
begin
  ShadowStacks := False;
  try
    if IsUserCetAvailableInEnvironment(USER_CET_ENVIRONMENT_WIN32_PROCESS) then
      ShadowStacks := True;
  except
    Log('CET: IsUserCetAvailableInEnvironment is missing (Windows before 10 version 2004)');
  end;
  if not ShadowStacks then
  begin
    Log('CET: no shadow stacks for apps on this PC, so nothing to check');
    Result := False;
    exit;
  end;

  SpecialApcs := False;
  NoOp := GetProcAddress(GetModuleHandle('kernel32.dll'), 'GetTickCount');
  if NoOp <> 0 then
  try
    if QueueUserAPC2(NoOp, GetCurrentThread(), 0,
        QUEUE_USER_APC_FLAGS_SPECIAL_USER_APC or QUEUE_USER_APC_CALLBACK_DATA_CONTEXT) then
      SpecialApcs := True;
  except
    Log('CET: QueueUserAPC2 is missing');
  end;
  if SpecialApcs then
    Log('CET: shadow stacks are on and Windows has the update .NET needs')
  else
    Log('CET: shadow stacks are on but Windows lacks the update .NET needs');
  Result := not SpecialApcs;
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
  if CetSupportMissing() then
  begin
    SuppressibleMsgBox(CustomMessage('CetSupportMissing'), mbCriticalError, MB_OK, IDOK);
    Result := False;
  end;
end;
