// Copyright Veldris Open Forge. MIT License.

using UnrealBuildTool;
using System.Collections.Generic;

public class VeldrisClientEditorTarget : TargetRules
{
	public VeldrisClientEditorTarget(TargetInfo Target) : base(Target)
	{
		Type = TargetType.Editor;
		DefaultBuildSettings = BuildSettingsVersion.V8;
		IncludeOrderVersion = EngineIncludeOrderVersion.Unreal5_9;
		ExtraModuleNames.Add("VeldrisClient");
	}
}
