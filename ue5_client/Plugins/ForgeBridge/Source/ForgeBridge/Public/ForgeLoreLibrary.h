// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Kismet/BlueprintFunctionLibrary.h"
#include "ForgeLoreLibrary.generated.h"

/**
 * Matches Rust `world_schema::LoreBook` and `game_data/books/starter_lore_books.json`.
 * Every book contains 10+ multi-page entries ready for Skyrim-style UMG two-page book widgets.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeLoreBook
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	FString Id;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	FString Title;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	FString Author;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	int32 EraYearsAgo = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	FString RegionTag;

	/** Optional quest clue identifier (empty if null in JSON). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	FString QuestClueTag;

	/** Full multi-page body text (typically 10-12 pages per book). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Lore")
	TArray<FString> Pages;
};

/**
 * Blueprint function library loading all 28+ multi-page Lore Books from
 * `game_data/books/starter_lore_books.json` (Books #1-25) and
 * `game_data/books/housing_thieves_books.json` (Books #26-28)
 * for immediate use in UMG two-page book widgets and HUD overlays.
 */
UCLASS()
class FORGEBRIDGE_API UForgeLoreLibrary : public UBlueprintFunctionLibrary
{
	GENERATED_BODY()

public:
	/** Resolve the default path to `starter_lore_books.json` across repo/editor/packaged layouts. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Lore")
	static FString ResolveDefaultLoreBooksPath();

	/** Resolve all default Lore Book JSON paths (`starter_lore_books.json` and `housing_thieves_books.json`). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Lore")
	static TArray<FString> ResolveDefaultLoreBookPaths();

	/** Load all 28 unique starter + housing/thieves Lore Books (302 pages total, cached after first load). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Lore")
	static TArray<FForgeLoreBook> LoadStarterBooks();

	/** Load all Lore Books (cached after first successful load unless a custom path is provided). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Lore")
	static bool LoadAllLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath = TEXT(""));

	/** Force a fresh reload of Lore Books from disk (useful during live AI-Agent authoring). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Lore")
	static bool ReloadLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath = TEXT(""));

	/** Find a specific Lore Book by its `id` (e.g. `book_0001_vaelors_oath`). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Lore")
	static bool FindLoreBookById(const FString& BookId, FForgeLoreBook& OutBook, FString CustomJsonPath = TEXT(""));

	/** Filter a loaded Lore Book array by `RegionTag` (case-insensitive substring match). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Lore")
	static TArray<FForgeLoreBook> FilterLoreBooksByRegion(const TArray<FForgeLoreBook>& AllBooks, const FString& RegionTag);

	/**
	 * Helper for Skyrim-style UMG two-page book widgets: given a 0-based `SpreadIndex`,
	 * returns left/right page text, 1-based page numbers, and total spread count.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Lore")
	static bool GetTwoPageSpread(
		const FForgeLoreBook& Book,
		int32 SpreadIndex,
		FString& OutLeftPage,
		FString& OutRightPage,
		int32& OutLeftPageNumber,
		int32& OutRightPageNumber,
		int32& OutTotalSpreads);

	/** Clear the in-memory Lore Book cache (also called automatically on module shutdown). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Lore")
	static void ClearCache();

private:
	static FString ResolveLoreBookFilePath(const FString& FileName);
	static FString ResolvePathsAndCacheKey(const FString& CustomJsonPath, TArray<FString>& OutPaths);
	static bool ParseLoreBooksFromFile(const FString& FilePath, TArray<FForgeLoreBook>& OutBooks);

	static TArray<FForgeLoreBook> CachedBooks;
	static FString CachedSourcePath;
};
