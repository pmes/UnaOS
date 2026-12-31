#include "gen.h"
int main(){R C=R(2)/sqrt(pi());
 printf("// small\n");R f(1);for(int k=0;k<=9;k++){if(k)f=f*R(k);R c=C/(f*R(2*k+1));if(k&1)c=R(0)-c;if(k<3){dd(c);printf(",\n");}else printf("%a,\n",c.d());}
 printf("// 2/sqrt(pi)\n");f256(C);printf("\n// table\n");
 for(int i=1;i<=96;i++){R c=R(i)/R(16);R a[20],b[20];b[0]=C*exp(R(0)-c*c);for(int k=0;k<18;k++)b[k+1]=R(-2)*(c*b[k]+(k?b[k-1]:R(0)))/R(k+1);
  a[0]=erf(c);for(int k=0;k<18;k++)a[k+1]=b[k]/R(k+1);
  printf("    {{");for(int k=0;k<4;k++){dd(a[k]);printf(", ");}printf("},\n     {");for(int k=4;k<=13;k++)printf("%a%s",a[k].d(),k<13?", ":"");printf("}}, // %d/16\n",i);}
}
