// Copyright Veldris Open Forge. MIT License.

using UnrealBuildTool;

public class VeldrisClient : ModuleRules
{
	public VeldrisClient(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"InputCore",
			"EnhancedInput",
			"ForgeBridge"
		});

		PrivateDependencyModuleNames.AddRange(new string[]
		{
		});
	}
}
