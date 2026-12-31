#import "objc_clean.h"

@implementation Loader

- (instancetype)initWithName:(NSString *)name {
    self = [super initWithNibName:nil bundle:nil];
    if (self) {
        _name = [name copy];
    }
    return self;
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    __weak typeof(self) weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
        if ([weakSelf.name isEqualToString:@"loader"]) {
            [weakSelf.delegate loader:weakSelf didChangeState:LoaderStateLoading];
        }
    });
}

@end
