#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, LoaderState) {
    LoaderStateIdle = 0,
    LoaderStateLoading,
};

@class Loader;

@protocol LoaderDelegate <NSObject>
@optional
- (void)loader:(Loader *)loader didChangeState:(LoaderState)state;
@end

NS_SWIFT_UI_ACTOR
@interface Loader : UIViewController

@property (nonatomic, weak, nullable) id<LoaderDelegate> delegate;
@property (nonatomic, copy) NSString *name;
@property (nonatomic, copy, nullable) void (^completion)(BOOL ok);

- (instancetype)initWithName:(NSString *)name NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;

@end

NS_ASSUME_NONNULL_END
